use std::{io, ptr, slice};
use windows_sys::Win32::{
    Foundation::ERROR_NOT_FOUND,
    Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    },
};

fn target(provider: &str) -> Vec<u16> {
    format!("CherryAir/{provider}")
        .encode_utf16()
        .chain([0])
        .collect()
}

pub fn read(provider: &str) -> Result<Option<String>, String> {
    let target = target(provider);
    let mut credential = ptr::null_mut();
    // CredReadW owns the returned buffer until it is released with CredFree.
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) == 0 {
            return credential_error().map(|_| None);
        }
        let data = &*credential;
        let result = if data.CredentialBlobSize == 0 {
            Ok(None)
        } else {
            let bytes =
                slice::from_raw_parts(data.CredentialBlob, data.CredentialBlobSize as usize);
            String::from_utf8(bytes.to_vec())
                .map(Some)
                .map_err(|_| format!("Kredensial {provider} tidak dapat dibaca."))
        };
        CredFree(credential.cast());
        result
    }
}

pub fn write(provider: &str, key: &str) -> Result<(), String> {
    let mut target = target(provider);
    let mut user: Vec<u16> = format!("{provider} API")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut bytes = key.as_bytes().to_vec();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: user.as_mut_ptr(),
        ..Default::default()
    };
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(format!(
            "Windows Credential Manager gagal menyimpan API key. {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

pub fn remove(provider: &str) -> Result<(), String> {
    let target = target(provider);
    if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        return credential_error();
    }
    Ok(())
}

fn credential_error() -> Result<(), String> {
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
        return Ok(());
    }
    Err(format!(
        "Windows Credential Manager tidak dapat diakses. {error}"
    ))
}
