//! 设备证书、吊销列表（CRL）与签发 / 校验。

use crate::{verify_with, ClusterRootKey, DeviceIdentity};
use ed25519_dalek::{Signature, VerifyingKey};
use resilmesh_core::error::{Code, RmError, RmResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// 设备证书（由集群根密钥签发）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCert {
    pub serial: u32,
    pub node_id: String,
    /// 设备 Ed25519 公钥（32 字节）。
    pub verify_key: Vec<u8>,
    /// 角色 code（owner/admin/commander/responder/member/guest）。
    pub role: String,
    /// 权限位（见 `resilmesh_core::permissions`）。
    pub permission_bits: u16,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

fn signing_bytes(c: &DeviceCert) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"resilmesh-device-cert/v1");
    let push = |out: &mut Vec<u8>, b: &[u8]| {
        out.extend_from_slice(&(b.len() as u32).to_be_bytes());
        out.extend_from_slice(b);
    };
    push(&mut out, &c.serial.to_be_bytes());
    push(&mut out, c.node_id.as_bytes());
    push(&mut out, &c.verify_key);
    push(&mut out, c.role.as_bytes());
    push(&mut out, &c.permission_bits.to_be_bytes());
    push(&mut out, &c.issued_at_ms.to_be_bytes());
    push(&mut out, &c.expires_at_ms.to_be_bytes());
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedCert {
    pub cert: DeviceCert,
    pub signature: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevocationList {
    pub epoch: u32,
    pub revoked_serials: BTreeSet<u32>,
    /// 对 (epoch + 排序后的 serials) 的 Ed25519 签名（主控签发时填写）。
    pub signature: Vec<u8>,
}

fn crl_bytes(epoch: u32, serials: &BTreeSet<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"resilmesh-crl/v1");
    out.extend_from_slice(&epoch.to_be_bytes());
    out.extend_from_slice(&(serials.len() as u32).to_be_bytes());
    for s in serials {
        out.extend_from_slice(&s.to_be_bytes());
    }
    out
}

impl RevocationList {
    pub fn new(epoch: u32) -> Self {
        RevocationList { epoch, revoked_serials: BTreeSet::new(), signature: Vec::new() }
    }

    pub fn revoke(&mut self, serial: u32) {
        self.revoked_serials.insert(serial);
        self.signature.clear();
    }

    pub fn is_revoked(&self, serial: u32) -> bool {
        self.revoked_serials.contains(&serial)
    }

    /// 重签 CRL（主控 / CRK 持有者）。
    pub fn sign(&mut self, crk: &ClusterRootKey) {
        self.signature = crk.sign(&crl_bytes(self.epoch, &self.revoked_serials));
    }

    pub fn verify(&self, vk: &VerifyingKey) -> bool {
        verify_with(vk, &crl_bytes(self.epoch, &self.revoked_serials), &self.signature)
    }
}

/// 主控签发设备证书。`now_ms` 为签发时间，`validity_ms` 为有效期。
pub fn issue_cert(
    crk: &ClusterRootKey,
    node_id: &str,
    identity: &DeviceIdentity,
    role: &str,
    permission_bits: u16,
    serial: u32,
    now_ms: u64,
    validity_ms: u64,
) -> SignedCert {
    let cert = DeviceCert {
        serial,
        node_id: node_id.to_string(),
        verify_key: identity.public_bytes().to_vec(),
        role: role.to_string(),
        permission_bits,
        issued_at_ms: now_ms,
        expires_at_ms: now_ms + validity_ms,
    };
    let signature = crk.sign(&signing_bytes(&cert));
    SignedCert { cert, signature }
}

/// 校验证书：签名、有效期、吊销列表。证书内的权限位是上限（房间内仍按角色矩阵再次校验）。
pub fn verify_cert(
    signed: &SignedCert,
    root_vk: &VerifyingKey,
    now_ms: u64,
    crl: &RevocationList,
) -> RmResult<()> {
    let sig = Signature::from_slice(&signed.signature)
        .map_err(|_| RmError::new(Code::CertInvalid, "malformed certificate signature"))?;
    root_vk
        .verify_strict(&signing_bytes(&signed.cert), &sig)
        .map_err(|_| RmError::new(Code::CertInvalid, "certificate signature verification failed"))?;
    if crl.is_revoked(signed.cert.serial) {
        return Err(RmError::new(Code::CertRevoked, format!("certificate serial {} revoked", signed.cert.serial)));
    }
    if now_ms > signed.cert.expires_at_ms {
        return Err(RmError::new(Code::CertInvalid, "certificate expired"));
    }
    if signed.cert.verify_key.len() != 32 {
        return Err(RmError::new(Code::CertInvalid, "certificate verify key must be 32 bytes"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (ClusterRootKey, DeviceIdentity, SignedCert, RevocationList) {
        let crk = ClusterRootKey::generate();
        let id = DeviceIdentity::generate();
        let signed = issue_cert(&crk, "phone-a", &id, "member", 0b11, 7, 1_000, 86_400_000);
        let crl = RevocationList::new(1);
        (crk, id, signed, crl)
    }

    #[test]
    fn valid_cert_passes() {
        let (crk, _, signed, crl) = setup();
        assert!(verify_cert(&signed, &crk.verifying_key(), 2_000, &crl).is_ok());
    }

    #[test]
    fn tampered_permission_bits_or_node_id_fail() {
        let (crk, _, mut signed, crl) = setup();
        signed.cert.permission_bits = 0x7FFF; // 提权
        let e = verify_cert(&signed, &crk.verifying_key(), 2_000, &crl).unwrap_err();
        assert_eq!(e.code, Code::CertInvalid);

        let (_, _, mut signed2, crl2) = setup();
        signed2.cert.node_id = "master".into();
        assert!(verify_cert(&signed2, &crk.verifying_key(), 2_000, &crl2).is_err());
    }

    #[test]
    fn revoked_cert_fails_with_cert_revoked() {
        let (crk, _, signed, mut crl) = setup();
        crl.revoke(7);
        crl.sign(&crk);
        let e = verify_cert(&signed, &crk.verifying_key(), 2_000, &crl).unwrap_err();
        assert_eq!(e.code, Code::CertRevoked);
        assert!(crl.verify(&crk.verifying_key()));
    }

    #[test]
    fn tampered_crl_fails_verification() {
        let (crk, _, _, mut crl) = setup();
        crl.revoke(1);
        crl.sign(&crk);
        assert!(crl.verify(&crk.verifying_key()));
        crl.revoked_serials.remove(&1);
        assert!(!crl.verify(&crk.verifying_key()));
    }

    #[test]
    fn expired_cert_and_wrong_root_fail() {
        let (crk, _, signed, crl) = setup();
        assert!(verify_cert(&signed, &crk.verifying_key(), 1_000 + 86_400_001, &crl).is_err());
        let other = ClusterRootKey::generate();
        assert!(verify_cert(&signed, &other.verifying_key(), 2_000, &crl).is_err());
    }

    #[test]
    fn crk_seed_recovery_is_deterministic() {
        let seed = [42u8; 32];
        let a = ClusterRootKey::from_seed(&seed);
        let b = ClusterRootKey::from_seed(&seed);
        assert_eq!(a.key_id, b.key_id);
        let room = crate::RoomKey::generate();
        let wrapped = a.wrap_room_key(&room, "r", 1);
        assert_eq!(b.unwrap_room_key(&wrapped, "r", 1).unwrap(), room);
    }
}