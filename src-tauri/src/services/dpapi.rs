pub use platform::{protect, unprotect};

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::ptr;

    use crate::error::{AppError, AppResult};

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    pub fn protect(data: &[u8]) -> AppResult<Vec<u8>> {
        transform(data, true, "Unable to protect the payload.")
    }

    pub fn unprotect(data: &[u8]) -> AppResult<Vec<u8>> {
        transform(data, false, "Unable to read the protected payload.")
    }

    fn transform(data: &[u8], protect: bool, failure: &str) -> AppResult<Vec<u8>> {
        let length = u32::try_from(data.len())
            .map_err(|_| AppError::Internal("The payload is too large to protect.".to_string()))?;
        let input = DataBlob {
            cb_data: length,
            pb_data: data.as_ptr().cast_mut(),
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let result = unsafe {
            if protect {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            }
        };
        if result == 0 {
            return Err(AppError::Internal(failure.to_string()));
        }
        if output.pb_data.is_null() || output.cb_data == 0 {
            return Ok(Vec::new());
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
        unsafe {
            LocalFree(output.pb_data.cast());
        }
        Ok(bytes)
    }
}

#[cfg(not(windows))]
mod platform {
    use crate::error::{AppError, AppResult};

    pub fn protect(_data: &[u8]) -> AppResult<Vec<u8>> {
        Err(AppError::Internal("DPAPI is unavailable.".to_string()))
    }

    pub fn unprotect(_data: &[u8]) -> AppResult<Vec<u8>> {
        Err(AppError::Internal("DPAPI is unavailable.".to_string()))
    }
}
