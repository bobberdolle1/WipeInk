//! One synchronous request on the release-check worker. No system browser state or redirects.
#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

use windows_sys::{Win32::Networking::WinHttp::*, w};

use super::{Error, FetchError, Version, release_version, valid_community_rel_path};

const MAX_BYTES: usize = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(20);

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, Error> {
        if raw.is_null() {
            Err(Error::Network)
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Each successful WinHTTP open transfers one handle to this owner.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(success: i32) -> Result<(), Error> {
    if success == 0 {
        Err(Error::Network)
    } else {
        Ok(())
    }
}

pub(super) fn fetch_community(
    relative_path: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    if !valid_community_rel_path(relative_path) {
        return Err(FetchError::InvalidPath);
    }
    let started = Instant::now();
    let object_utf16: Vec<u16> = format!("/bobberdolle1/WipeInk/main/community/{relative_path}\0")
        .encode_utf16()
        .collect();
    let map_err = |err: Error| match err {
        Error::Network => FetchError::Network,
        Error::Http(code) => FetchError::Http(code),
        Error::InvalidResponse => FetchError::TooLarge,
    };

    // SAFETY: WinHTTP is synchronous. All UTF-16 buffers are NUL-terminated and live
    // across the request; Handle drops children safely via Rust drop order (reverse of init).
    let session;
    let connection;
    let request;
    unsafe {
        session = Handle::new(WinHttpOpen(
            w!("WipeInk"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))
        .map_err(map_err)?;
        check(WinHttpSetTimeouts(session.0, 3_000, 4_000, 4_000, 6_000)).map_err(map_err)?;
        connection = Handle::new(WinHttpConnect(
            session.0,
            w!("raw.githubusercontent.com"),
            443,
            0,
        ))
        .map_err(map_err)?;
        request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            object_utf16.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))
        .map_err(map_err)?;
        let disabled =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        check(WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const disabled).cast(),
            size_of::<u32>() as u32,
        ))
        .map_err(map_err)?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0)).map_err(map_err)?;
        check(WinHttpReceiveResponse(request.0, null_mut())).map_err(map_err)?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ))
        .map_err(map_err)?;
        if status != 200 {
            return Err(FetchError::Http(status));
        }
    }

    let mut body = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if started.elapsed() >= DEADLINE {
            return Err(FetchError::Network);
        }
        let mut count = 0u32;
        // SAFETY: WinHTTP writes at most chunk.len() bytes and initializes count on success.
        check(unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut count,
            )
        })
        .map_err(map_err)?;
        if count == 0 {
            return Ok(body);
        }
        if body.len() + count as usize > max_bytes {
            return Err(FetchError::TooLarge);
        }
        body.extend_from_slice(&chunk[..count as usize]);
    }
}

pub(super) fn latest() -> Result<Version, Error> {
    let started = Instant::now();
    // SAFETY: WinHTTP is synchronous. UTF-16 literals are static and NUL-terminated;
    // parent handles outlive their children. All buffers below live through the call.
    let session;
    let connection;
    let request;
    unsafe {
        session = Handle::new(WinHttpOpen(
            w!("WipeInk"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 3_000, 4_000, 4_000, 5_000))?;
        connection = Handle::new(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            w!("/repos/bobberdolle1/WipeInk/releases/latest"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))?;
        let disabled =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        check(WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const disabled).cast(),
            size_of::<u32>() as u32,
        ))?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ))?;
        if status != 200 {
            return Err(Error::Http(status));
        }
    }

    let mut body = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        // The receive timeout alone would allow an endless slow trickle of bytes.
        if started.elapsed() >= DEADLINE {
            return Err(Error::Network);
        }
        let mut count = 0u32;
        // SAFETY: WinHTTP writes at most chunk.len() bytes and initializes count on success.
        check(unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut count,
            )
        })?;
        if count == 0 {
            return release_version(&body).ok_or(Error::InvalidResponse);
        }
        if body.len() + count as usize > MAX_BYTES {
            return Err(Error::InvalidResponse);
        }
        body.extend_from_slice(&chunk[..count as usize]);
    }
}
