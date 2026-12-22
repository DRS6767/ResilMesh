//! CRC 实现：CRC-32C（Castagnoli，多项式 0x1EDC6F41，反射 0x82F63B78）与 CRC-16/CCITT-FALSE。

const CRC32C_POLY: u32 = 0x82F6_3B78;

/// 计算 CRC-32C。标准测试向量：`crc32c(b"123456789") == 0xE3069283`。
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (CRC32C_POLY & mask);
        }
    }
    !crc
}

/// CRC-16/CCITT-FALSE：初始值 0xFFFF，多项式 0x1021，不反射，不异或输出。
pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_standard_vector() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(b""), 0);
    }

    #[test]
    fn crc16_ccitt_false_standard_vector() {
        assert_eq!(crc16_ccitt(b"123456789"), 0x29B1);
    }

    #[test]
    fn single_bit_flip_changes_crc32c() {
        let a = crc32c(b"resilmesh-frame");
        let mut d = b"resilmesh-frame".to_vec();
        d[3] ^= 0x40;
        assert_ne!(a, crc32c(&d));
    }
}