//! Diagnostic readers run under Relay's Windows account. Do not inherit the default pipe ACL.
use std::{ffi::c_void, io, mem::size_of_val};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetTokenInformation(
        token: *mut c_void,
        class: u32,
        data: *mut c_void,
        len: u32,
        written: *mut u32,
    ) -> i32;
    fn InitializeAcl(acl: *mut c_void, size: u32, revision: u32) -> i32;
    fn AddAccessAllowedAce(acl: *mut c_void, revision: u32, mask: u32, sid: *mut c_void) -> i32;
    fn InitializeSecurityDescriptor(sd: *mut c_void, revision: u32) -> i32;
    fn SetSecurityDescriptorOwner(sd: *mut c_void, sid: *mut c_void, defaulted: i32) -> i32;
    fn SetSecurityDescriptorDacl(
        sd: *mut c_void,
        present: i32,
        acl: *mut c_void,
        defaulted: i32,
    ) -> i32;
}

pub(crate) fn create(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    const TOKEN_USER: u32 = 1;
    const ACL_REVISION: u32 = 2;
    const GENERIC_ALL: u32 = 0x10000000;
    let mut user = [0usize; 32];
    let mut acl = [0u32; 32];
    let mut descriptor = [0usize; 5];
    let mut written = 0;
    let sd = descriptor.as_mut_ptr().cast();
    let access = acl.as_mut_ptr().cast();
    // GetCurrentProcessToken() is the Windows 8+ query-only pseudo-handle (-4).
    // TOKEN_USER starts with a SID pointer into the aligned caller buffer.
    unsafe {
        if GetTokenInformation(
            (-4isize) as *mut c_void,
            TOKEN_USER,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut written,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let sid = user[0] as *mut c_void;
        if InitializeAcl(access, size_of_val(&acl) as u32, ACL_REVISION) == 0
            || AddAccessAllowedAce(access, ACL_REVISION, GENERIC_ALL, sid) == 0
            || InitializeSecurityDescriptor(sd, 1) == 0
            || SetSecurityDescriptorOwner(sd, sid, 0) == 0
            || SetSecurityDescriptorDacl(sd, 1, access, 0) == 0
        {
            return Err(io::Error::last_os_error());
        }
        // All referenced buffers remain live until CreateNamedPipe returns.
        let mut attributes = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            descriptor: sd,
            inherit: 0,
        };
        ServerOptions::new()
            .access_inbound(false)
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .create_with_security_attributes_raw(
                name,
                (&mut attributes as *mut SecurityAttributes).cast(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::windows::io::AsRawHandle, ptr::null_mut};
    use windows::Win32::Foundation::{HLOCAL, LocalFree};

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn GetSecurityInfo(
            handle: *mut c_void,
            kind: u32,
            info: u32,
            owner: *mut *mut c_void,
            group: *mut *mut c_void,
            dacl: *mut *mut c_void,
            sacl: *mut *mut c_void,
            sd: *mut *mut c_void,
        ) -> u32;
        fn GetAce(acl: *mut c_void, index: u32, ace: *mut *mut c_void) -> i32;
        fn EqualSid(left: *mut c_void, right: *mut c_void) -> i32;
    }

    #[tokio::test]
    async fn only_the_owner_can_read_each_diagnostic_pipe_instance() {
        let name = format!(r"\\.\pipe\Relay.Test.{}", std::process::id());
        let mut first = create(&name, true).unwrap();
        // The authorized reader must still be able to connect to the output-only pipe.
        let mut reader = tokio::net::windows::named_pipe::ClientOptions::new()
            .write(false)
            .open(&name)
            .unwrap();
        first.connect().await.unwrap();
        let next = create(&name, false).unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut first, &[7])
            .await
            .unwrap();
        let mut value = [0];
        tokio::io::AsyncReadExt::read_exact(&mut reader, &mut value)
            .await
            .unwrap();
        assert_eq!(value, [7]);
        for server in [first, next] {
            let (mut owner, mut acl, mut sd) = (null_mut(), null_mut(), null_mut());
            // SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION.
            unsafe {
                assert_eq!(
                    GetSecurityInfo(
                        server.as_raw_handle(),
                        6,
                        5,
                        &mut owner,
                        null_mut(),
                        &mut acl,
                        null_mut(),
                        &mut sd
                    ),
                    0
                );
                assert!(!acl.is_null() && !owner.is_null());
                let mut ace = null_mut();
                let first_found = GetAce(acl, 0, &mut ace) != 0;
                let owner_only = first_found
                    && *ace.cast::<u8>() == 0
                    && EqualSid(ace.byte_add(8), owner) != 0
                    && GetAce(acl, 1, &mut ace) == 0;
                let _ = LocalFree(Some(HLOCAL(sd)));
                assert!(owner_only, "expected one allow ACE for the owner");
            }
        }
    }
}
