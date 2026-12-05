use bytes::{Buf, BufMut, Bytes, BytesMut};

use super::{DecodeError, EncodeError};

/// The largest value a Variable Byte Integer can hold, which also caps the Remaining Length...
pub(crate) const MAX_VARIABLE_INTEGER: usize = 268_435_455;

/// Reads the MQTT data representations from the body of one packet.
pub(crate) struct Reader(Bytes);

impl Reader {
    pub(crate) fn new(bytes: Bytes) -> Self {
        Self(bytes)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn u8(&mut self) -> Result<u8, DecodeError> {
        self.ensure(1)?;
        Ok(self.0.get_u8())
    }

    pub(crate) fn u16(&mut self) -> Result<u16, DecodeError> {
        self.ensure(2)?;
        Ok(self.0.get_u16())
    }

    pub(crate) fn u32(&mut self) -> Result<u32, DecodeError> {
        self.ensure(4)?;
        Ok(self.0.get_u32())
    }

    pub(crate) fn packet_id(&mut self) -> Result<u16, DecodeError> {
        match self.u16()? {
            0 => Err(DecodeError::Protocol("packet identifier is zero")),
            id => Ok(id),
        }
    }

    pub(crate) fn variable_integer(&mut self) -> Result<u32, DecodeError> {
        let mut value = 0;
        for shift in [0, 7, 14, 21] {
            let byte = self.u8()?;
            if byte == 0 && shift > 0 {
                return Err(DecodeError::Malformed("variable byte integer is not minimally encoded"));
            }
            value |= u32::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(DecodeError::Malformed(
            "variable byte integer is longer than four bytes",
        ))
    }

    pub(crate) fn binary(&mut self) -> Result<Bytes, DecodeError> {
        let length = usize::from(self.u16()?);
        self.ensure(length)?;
        Ok(self.0.split_to(length))
    }

    pub(crate) fn string(&mut self) -> Result<String, DecodeError> {
        let bytes = self.binary()?;
        let text = std::str::from_utf8(&bytes).map_err(|_| DecodeError::Malformed("string is not valid UTF-8"))?;
        if text.contains('\0') {
            return Err(DecodeError::Malformed("string contains the null character"));
        }
        Ok(text.to_owned())
    }

    pub(crate) fn take(&mut self, length: usize) -> Result<Reader, DecodeError> {
        self.ensure(length)?;
        Ok(Reader(self.0.split_to(length)))
    }

    pub(crate) fn rest(&mut self) -> Bytes {
        std::mem::take(&mut self.0)
    }

    fn ensure(&self, length: usize) -> Result<(), DecodeError> {
        if self.0.len() < length {
            return Err(DecodeError::Malformed("packet is shorter than its contents"));
        }
        Ok(())
    }
}

/// Writes the MQTT data representations into a packet body.
pub(crate) trait Writer {
    fn put_variable_integer(&mut self, value: usize) -> Result<(), EncodeError>;
    fn put_binary(&mut self, bytes: &[u8]) -> Result<(), EncodeError>;
    fn put_string(&mut self, text: &str) -> Result<(), EncodeError>;
}

impl Writer for BytesMut {
    fn put_variable_integer(&mut self, mut value: usize) -> Result<(), EncodeError> {
        if value > MAX_VARIABLE_INTEGER {
            return Err(EncodeError::PacketTooLarge);
        }
        loop {
            let byte = (value % 128) as u8;
            value /= 128;
            if value == 0 {
                self.put_u8(byte);
                return Ok(());
            }
            self.put_u8(byte | 0x80);
        }
    }

    fn put_binary(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        let length = u16::try_from(bytes.len()).map_err(|_| EncodeError::FieldTooLong)?;
        self.put_u16(length);
        self.put_slice(bytes);
        Ok(())
    }

    fn put_string(&mut self, text: &str) -> Result<(), EncodeError> {
        self.put_binary(text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable_integer(value: usize) -> Vec<u8> {
        let mut out = BytesMut::new();
        out.put_variable_integer(value).unwrap();
        out.to_vec()
    }

    #[test]
    fn variable_integers_use_the_boundaries_from_the_specification() {
        assert_eq!(variable_integer(0), [0x00]);
        assert_eq!(variable_integer(127), [0x7F]);
        assert_eq!(variable_integer(128), [0x80, 0x01]);
        assert_eq!(variable_integer(16_383), [0xFF, 0x7F]);
        assert_eq!(variable_integer(16_384), [0x80, 0x80, 0x01]);
        assert_eq!(variable_integer(2_097_151), [0xFF, 0xFF, 0x7F]);
        assert_eq!(variable_integer(2_097_152), [0x80, 0x80, 0x80, 0x01]);
        assert_eq!(variable_integer(MAX_VARIABLE_INTEGER), [0xFF, 0xFF, 0xFF, 0x7F]);
        assert_eq!(
            BytesMut::new().put_variable_integer(MAX_VARIABLE_INTEGER + 1),
            Err(EncodeError::PacketTooLarge)
        );
    }

    #[test]
    fn variable_integers_round_trip() {
        for value in [0, 1, 127, 128, 300, 16_384, 2_097_152, MAX_VARIABLE_INTEGER] {
            let mut reader = Reader::new(Bytes::from(variable_integer(value)));
            assert_eq!(reader.variable_integer().unwrap() as usize, value);
            assert!(reader.is_empty());
        }
    }

    #[test]
    fn overlong_variable_integers_are_malformed() {
        let mut five_bytes = Reader::new(Bytes::from_static(&[0xFF, 0xFF, 0xFF, 0xFF, 0x7F]));
        assert!(matches!(five_bytes.variable_integer(), Err(DecodeError::Malformed(_))));

        let mut padded = Reader::new(Bytes::from_static(&[0x80, 0x00]));
        assert!(matches!(padded.variable_integer(), Err(DecodeError::Malformed(_))));
    }

    #[test]
    fn strings_must_be_valid_utf8_without_null_characters() {
        let mut valid = Reader::new(Bytes::from_static(&[0x00, 0x03, b'a', 0xC3, 0xA9]));
        assert_eq!(valid.string().unwrap(), "aé");

        let mut surrogate = Reader::new(Bytes::from_static(&[0x00, 0x03, 0xED, 0xA0, 0x80]));
        assert!(matches!(surrogate.string(), Err(DecodeError::Malformed(_))));

        let mut null = Reader::new(Bytes::from_static(&[0x00, 0x01, 0x00]));
        assert!(matches!(null.string(), Err(DecodeError::Malformed(_))));

        let mut truncated = Reader::new(Bytes::from_static(&[0x00, 0x05, b'a']));
        assert!(matches!(truncated.string(), Err(DecodeError::Malformed(_))));
    }

    #[test]
    fn fields_longer_than_two_byte_lengths_are_rejected() {
        let long = "x".repeat(65_536);
        assert_eq!(BytesMut::new().put_string(&long), Err(EncodeError::FieldTooLong));
        assert!(BytesMut::new().put_string(&long[..65_535]).is_ok());
    }
}
