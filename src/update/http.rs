//! Synchronous WinHTTP on the update worker. Never forward cookies, credentials
//! or referers, and never include temporary asset URLs in user-facing errors.
use std::{
    ffi::c_void,
    mem::size_of_val,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn error() -> String {
    format!(
        "Could not contact GitHub. {}",
        std::io::Error::last_os_error()
    )
}

fn handle(raw: *mut c_void) -> Result<Handle, String> {
    if raw.is_null() {
        Err(error())
    } else {
        Ok(Handle(raw))
    }
}

fn check(ok: i32) -> Result<(), String> {
    if ok == 0 {
        Err(error())
    } else {
        Ok(())
    }
}

// Pass the validated host and the origin-form request target separately to
// WinHTTP. Keep the CDN's signed query intact, including its percent escapes.
fn target(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    if !matches!(
        host,
        "github.com"
            | "api.github.com"
            | "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
    ) || path.starts_with("//")
        || path.contains(['\\', '#'])
        || !path.bytes().all(|b| b.is_ascii_graphic())
    {
        return None;
    }
    Some((host, path))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

impl Handle {
    fn header(&self, query: u32, buf: &mut [u16]) -> Result<String, String> {
        let mut bytes = size_of_val(buf) as u32;
        unsafe {
            check(WinHttpQueryHeaders(
                self.0,
                query,
                null(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ))?;
        }
        // WinHTTP reports bytes excluding the terminating wide NUL.
        String::from_utf16(&buf[..bytes as usize / 2])
            .map_err(|_| "Invalid GitHub response.".into())
    }
}

pub(super) fn get(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut url = url.to_owned();
    let deadline = Instant::now() + Duration::from_secs(180);
    // All calls are synchronous. Native handles drop in reverse creation order.
    unsafe {
        let session = handle(WinHttpOpen(
            w!("Silicon-Updater"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 5000, 10000, 10000, 30000))?;
        for _ in 0..5 {
            let (host, path) = target(&url).ok_or("Unexpected GitHub download address.")?;
            let connection = handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
            let request = handle(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY,
            ))?;
            let disabled = WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION;
            check(WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disabled as *const u32).cast(),
                size_of_val(&disabled) as u32,
            ))?;
            check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
            check(WinHttpReceiveResponse(request.0, null_mut()))?;
            match request
                .header(WINHTTP_QUERY_STATUS_CODE, &mut [0; 8])?
                .as_str()
            {
                "301" | "302" | "303" | "307" | "308" => {
                    url = request.header(WINHTTP_QUERY_LOCATION, &mut [0; 8192])?;
                    continue;
                }
                "200" => {}
                code => return Err(format!("GitHub returned HTTP {code}. Try again later.")),
            }
            let mut out = Vec::new();
            let mut chunk = [0u8; 32768];
            loop {
                if Instant::now() > deadline {
                    return Err("GitHub download timed out.".into());
                }
                let mut read = 0;
                check(WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    &mut read,
                ))?;
                if read == 0 {
                    return Ok(out);
                }
                if read as usize > limit - out.len() {
                    return Err("GitHub download exceeded the size limit.".into());
                }
                out.extend_from_slice(&chunk[..read as usize]);
            }
        }
    }
    Err("Too many GitHub redirects.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls_preserve_the_signed_query() {
        assert!(target("https://api.github.com/repos/dormonf/Silicon/releases/latest").is_some());
        assert!(
            target("https://github.com/dormonf/Silicon/releases/download/v2/update.zip").is_some()
        );
        for cdn in [
            "release-assets.githubusercontent.com",
            "objects.githubusercontent.com",
        ] {
            let path = "/assets/download?sig=Ab%2B2%3D&file=release.zip";
            assert_eq!(target(&format!("https://{cdn}{path}")), Some((cdn, path)));
        }
    }

    #[test]
    fn reject_untrusted_or_ambiguous_redirects() {
        for url in [
            "http://github.com/test",
            "https://github.com:8443/file",
            "https://github.com@example.com/file",
            "https://user@github.com/file",
            "https://github.com.example.org/file",
            "https://other.githubusercontent.com/file",
            "//github.com/file",
            "https://github.com//example.com/file",
            "https://github.com/\\example.com/file",
            "https://github.com/file\r\nheader",
            "https://github.com/test\0extra",
            "https://github.com/a#b",
        ] {
            assert!(target(url).is_none(), "{url:?}");
        }
    }
}
