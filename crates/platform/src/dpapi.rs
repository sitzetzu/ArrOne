use arrone_core::{Cipher, Result};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

/// Windows DPAPI, current user. The result cannot be opened on another PC or account.
pub struct Dpapi;

impl Cipher for Dpapi {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
        run(plain, true)
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>> {
        run(sealed, false)
    }
}

fn run(input: &[u8], seal: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(input.len()).map_err(|_| "secret too large")?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: `input` outlives the call and is not written to; unused parameters are null.
    let ok = unsafe {
        if seal {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(format!("DPAPI: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: on success Windows returns `cbData` bytes that we must free with LocalFree.
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tamper() {
        let mut sealed = Dpapi.seal(b"sekret").unwrap();
        assert_eq!(Dpapi.open(&sealed).unwrap(), b"sekret");
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(Dpapi.open(&sealed).is_err());
    }
}
