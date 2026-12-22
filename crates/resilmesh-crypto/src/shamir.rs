//! (t, n) Shamir 秘密共享（GF(2^8)，不可约多项式 0x11B），用于集群根密钥 CRK 的离线恢复分片。
//!
//! 每片格式：`[x(1 byte) | y_0..y_{len-1}]`。为了能检测"分片数量不足 / 分片错误"，
//! 封装格式 `split_secret` 会先附加 4 字节 SHA-256 校验前缀；`recover_secret` 会校验此前缀。

use rand_core::{OsRng, RngCore};
use resilmesh_core::error::{Code, RmError, RmResult};
use sha2::{Digest, Sha256};

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1B;
        }
        b >>= 1;
    }
    p
}

fn gf_pow(mut a: u8, mut e: u16) -> u8 {
    let mut r = 1u8;
    while e > 0 {
        if e & 1 == 1 {
            r = gf_mul(r, a);
        }
        a = gf_mul(a, a);
        e >>= 1;
    }
    r
}

fn gf_inv(a: u8) -> u8 {
    // a^(254) in GF(256)
    gf_pow(a, 254)
}

/// 直接对任意长度字节串做 (t, n) 共享（不加校验前缀）。
pub fn split_raw(secret: &[u8], threshold: u8, n: u8) -> RmResult<Vec<(u8, Vec<u8>)>> {
    if threshold < 2 || threshold > n || n == 0 {
        return Err(RmError::new(Code::Internal, "invalid Shamir parameters: require 2 <= t <= n <= 255"));
    }
    let mut rng = OsRng;
    let mut shares: Vec<(u8, Vec<u8>)> = (1..=n).map(|x| (x, vec![0u8; secret.len()])).collect();
    for (byte_idx, &s) in secret.iter().enumerate() {
        // 随机多项式 f(x) = s + c1 x + ... + c_{t-1} x^{t-1}
        let mut coeffs = vec![0u8; threshold as usize];
        coeffs[0] = s;
        for c in coeffs.iter_mut().skip(1) {
            let mut b = [0u8; 1];
            rng.fill_bytes(&mut b);
            *c = b[0];
        }
        for (x, share) in shares.iter_mut() {
            let mut y = 0u8;
            let mut xp = 1u8;
            for &c in &coeffs {
                y ^= gf_mul(c, xp);
                xp = gf_mul(xp, *x);
            }
            share[byte_idx] = y;
        }
    }
    Ok(shares)
}

/// 从至少 t 个分片恢复秘密（拉格朗日插值在 x=0 处求值）。
pub fn recover_raw(shares: &[(u8, Vec<u8>)]) -> RmResult<Vec<u8>> {
    if shares.is_empty() {
        return Err(RmError::new(Code::Internal, "no Shamir shares provided"));
    }
    let len = shares[0].1.len();
    if shares.iter().any(|(_, y)| y.len() != len) {
        return Err(RmError::new(Code::Internal, "Shamir shares have inconsistent lengths"));
    }
    // 检查 x 不重复且非 0
    let mut xs: Vec<u8> = shares.iter().map(|(x, _)| *x).collect();
    xs.sort_unstable();
    xs.dedup();
    if xs.len() != shares.len() || xs.contains(&0) {
        return Err(RmError::new(Code::Internal, "invalid or duplicate Shamir share indices"));
    }
    let mut secret = vec![0u8; len];
    for (i, &(xi, ref yi)) in shares.iter().enumerate() {
        // lambda_i(0) = prod_{j != i} x_j / (x_j - x_i)  (GF256 加法 = 异或)
        let mut num = 1u8;
        let mut den = 1u8;
        for (j, &(xj, _)) in shares.iter().enumerate() {
            if i == j {
                continue;
            }
            num = gf_mul(num, xj);
            den = gf_mul(den, xj ^ xi);
        }
        let lambda = gf_mul(num, gf_inv(den));
        for k in 0..len {
            secret[k] ^= gf_mul(yi[k], lambda);
        }
    }
    Ok(secret)
}

fn checksum(secret: &[u8]) -> [u8; 4] {
    let d = Sha256::digest(secret);
    [d[0], d[1], d[2], d[3]]
}

/// 带校验的 CRK 分片：秘密前附加 4 字节 SHA-256 前缀。返回 `(x, share_bytes)`。
pub fn split_secret(secret: &[u8], threshold: u8, n: u8) -> RmResult<Vec<(u8, Vec<u8>)>> {
    let mut payload = Vec::with_capacity(secret.len() + 4);
    payload.extend_from_slice(&checksum(secret));
    payload.extend_from_slice(secret);
    split_raw(&payload, threshold, n)
}

/// 恢复并校验；分片不足或错误时返回错误（不会静默返回错误秘密）。
pub fn recover_secret(shares: &[(u8, Vec<u8>)]) -> RmResult<Vec<u8>> {
    let payload = recover_raw(shares)?;
    if payload.len() < 5 {
        return Err(RmError::new(Code::Internal, "recovered Shamir payload too short"));
    }
    let (prefix, secret) = payload.split_at(4);
    if prefix != checksum(secret) {
        return Err(RmError::new(Code::CertInvalid, "Shamir recovery checksum mismatch (insufficient or corrupt shares)"));
    }
    Ok(secret.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gf_mul_basic_properties() {
        assert_eq!(gf_mul(0, 5), 0);
        assert_eq!(gf_mul(1, 5), 5);
        for a in 1..=255u8 {
            assert_eq!(gf_mul(a, gf_inv(a)), 1);
        }
    }

    #[test]
    fn three_of_five_recovers_secret() {
        let secret = [7u8; 32];
        let shares = split_secret(&secret, 3, 5).unwrap();
        assert_eq!(shares.len(), 5);
        let recovered = recover_secret(&[shares[0].clone(), shares[2].clone(), shares[4].clone()]).unwrap();
        assert_eq!(recovered, secret);
    }

    #[test]
    fn insufficient_shares_are_rejected_by_checksum() {
        let secret = [9u8; 32];
        let shares = split_secret(&secret, 3, 5).unwrap();
        assert!(recover_secret(&shares[..2]).is_err());
    }

    #[test]
    fn corrupt_share_is_detected() {
        let secret = [3u8; 16];
        let mut shares = split_secret(&secret, 2, 3).unwrap();
        shares[1].1[0] ^= 0xFF;
        assert!(recover_secret(&[shares[0].clone(), shares[1].clone()]).is_err());
    }

    #[test]
    fn crk_seed_can_be_recovered_from_shamir_shares() {
        let seed = [11u8; 32];
        let shares = split_secret(&seed, 3, 5).unwrap();
        let rec = recover_secret(&[shares[1].clone(), shares[3].clone(), shares[4].clone()]).unwrap();
        let crk = crate::ClusterRootKey::from_seed(&{
            let mut a = [0u8; 32];
            a.copy_from_slice(&rec);
            a
        });
        assert_eq!(crk.key_id, crate::ClusterRootKey::from_seed(&seed).key_id);
    }
}