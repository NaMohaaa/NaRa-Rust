//! Windows' own way to go online: it uses the proxy and the certificates that are set up on the PC.

use nara_core::log;
use nara_core::updates::{Answer, Web, WebError};
use std::ffi::c_void;
use std::io::{self, Read};
use std::time::Duration;
use url::Url;
use windows::Win32::Foundation::{E_FAIL, WIN32_ERROR};
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED, ERROR_WINHTTP_SECURE_CERT_CN_INVALID,
    ERROR_WINHTTP_SECURE_CERT_DATE_INVALID, ERROR_WINHTTP_SECURE_CERT_REVOKED,
    ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE, ERROR_WINHTTP_SECURE_CHANNEL_ERROR,
    ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_SECURE_INVALID_CA,
    ERROR_WINHTTP_SECURE_INVALID_CERT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_SECURE_PROTOCOLS,
    WINHTTP_OPTION_SERVER_CERT_CONTEXT, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_LOCATION,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::Win32::Security::Cryptography::{CERT_CONTEXT, CertFreeCertificateContext};
use windows::core::{Error, HSTRING, PCWSTR, PWSTR, Result, w};

const NOT_SECURE: [u32; 9] = [
    ERROR_WINHTTP_SECURE_FAILURE,
    ERROR_WINHTTP_SECURE_CHANNEL_ERROR,
    ERROR_WINHTTP_SECURE_INVALID_CA,
    ERROR_WINHTTP_SECURE_INVALID_CERT,
    ERROR_WINHTTP_SECURE_CERT_CN_INVALID,
    ERROR_WINHTTP_SECURE_CERT_DATE_INVALID,
    ERROR_WINHTTP_SECURE_CERT_REVOKED,
    ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE,
    ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED,
];

#[derive(Debug, Default)]
pub struct WinHttp {
    /// Only for a server inside a test.
    pub(super) allows_plain: bool,
}

/// Closed once, by whoever has it.
struct Handle(*mut c_void);

// SAFETY: these handles belong to no thread, and only one uses it at a time.
unsafe impl Send for Handle {}

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Self(handle))
        }
    }

    fn set(&self, option: u32, value: u32) -> Result<()> {
        // SAFETY: the option takes a number of four bytes.
        unsafe { WinHttpSetOption(Some(self.0), option, Some(&value.to_ne_bytes())) }
    }

    /// Whether the answer to this request came from a server that has shown one.
    fn has_certificate(&self) -> bool {
        let mut certificate: *const CERT_CONTEXT = std::ptr::null();
        let mut size = size_of_val(&certificate) as u32;
        let place = (&raw mut certificate).cast();
        let option = WINHTTP_OPTION_SERVER_CERT_CONTEXT;
        // SAFETY: there is room for one pointer. Windows hands over a certificate that has to be given back.
        unsafe {
            if WinHttpQueryOption(self.0, option, Some(place), &mut size).is_err()
                || certificate.is_null()
            {
                return false;
            }
            let _ = CertFreeCertificateContext(Some(certificate));
        }
        true
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: `new` got it, and nobody uses it after this.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

impl Web for WinHttp {
    fn get(
        &self,
        address: &Url,
        headers: &[(&str, &str)],
        patience: Duration,
    ) -> std::result::Result<Answer, WebError> {
        let is_secure = address.scheme() == "https";
        if !is_secure && !self.allows_plain {
            return Err(WebError::NotSecure);
        }
        ask(address, is_secure, headers, patience).map_err(|error| {
            log::warn(format_args!(
                "{}: {error}",
                address.host_str().unwrap_or("")
            ));
            let code = WIN32_ERROR::from_error(&error);
            match code {
                Some(code) if NOT_SECURE.contains(&code.0) => WebError::NotSecure,
                _ => WebError::NoConnection,
            }
        })
    }
}

fn ask(
    address: &Url,
    is_secure: bool,
    headers: &[(&str, &str)],
    patience: Duration,
) -> Result<Answer> {
    let host = HSTRING::from(address.host_str().unwrap_or(""));
    let port = address.port_or_known_default().unwrap_or(443);
    let query = address.query().map(|query| format!("?{query}"));
    let what = format!("{}{}", address.path(), query.unwrap_or_default());
    let flags = match is_secure {
        true => WINHTTP_FLAG_SECURE,
        false => WINHTTP_OPEN_REQUEST_FLAGS(0),
    };
    let patience = i32::try_from(patience.as_millis())
        .unwrap_or(i32::MAX)
        .max(1);
    // SAFETY: every text lives longer than the call that reads it, and each handle is closed after those that were made from it.
    let (session, connection, request) = unsafe {
        let automatic = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = WinHttpOpen(PCWSTR::null(), automatic, PCWSTR::null(), PCWSTR::null(), 0);
        let session = Handle::new(session)?;
        WinHttpSetTimeouts(session.0, patience, patience, patience, patience)?;
        let newest = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        // Windows 10 does not know the newer one.
        if session
            .set(WINHTTP_OPTION_SECURE_PROTOCOLS, newest)
            .is_err()
        {
            session.set(
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
            )?;
        }
        let connection = Handle::new(WinHttpConnect(session.0, &host, port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(what),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        ))?;
        (session, connection, request)
    };
    let without =
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
    request.set(WINHTTP_OPTION_DISABLE_FEATURE, without)?;
    let headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let headers: Vec<u16> = headers.encode_utf16().collect();
    // The place of an empty list is no address, and Windows looks at it all the same.
    let headers = (!headers.is_empty()).then_some(&headers[..]);
    // SAFETY: the texts outlive the call, and nothing is sent after them.
    unsafe {
        WinHttpSendRequest(request.0, headers, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
    }
    if is_secure && !request.has_certificate() {
        // A proxy has answered instead, because it does not let anybody through.
        return Err(Error::new(
            E_FAIL,
            format!(
                "the proxy says {:?}",
                header(&request, WINHTTP_QUERY_STATUS_CODE)
            ),
        ));
    }
    let status = header(&request, WINHTTP_QUERY_STATUS_CODE).and_then(|text| text.parse().ok());
    let length = header(&request, WINHTTP_QUERY_CONTENT_LENGTH).and_then(|text| text.parse().ok());
    Ok(Answer {
        status: status.unwrap_or(0),
        location: header(&request, WINHTTP_QUERY_LOCATION),
        length,
        body: Box::new(Body {
            left: length,
            request,
            _connection: connection,
            _session: session,
        }),
    })
}

/// `None` when it was not sent.
fn header(request: &Handle, which: u32) -> Option<String> {
    let mut bytes = 0;
    let query = |space: Option<*mut c_void>, bytes: &mut u32| {
        // SAFETY: the first time there is no space and only the length comes back, the second time there is as much as it said.
        unsafe {
            WinHttpQueryHeaders(
                request.0,
                which,
                PCWSTR::null(),
                space,
                bytes,
                std::ptr::null_mut(),
            )
        }
    };
    let _ = query(None, &mut bytes);
    let mut text = vec![0_u16; (bytes as usize).div_ceil(2)];
    if text.is_empty() {
        return None;
    }
    query(Some(text.as_mut_ptr().cast()), &mut bytes).ok()?;
    let length = text.iter().position(|&unit| unit == 0);
    // SAFETY: the zero is inside the text.
    let text = length.and_then(|_| unsafe { PWSTR(text.as_mut_ptr()).to_string() }.ok());
    text.filter(|text| !text.is_empty())
}

struct Body {
    /// Windows does not say when the connection ended too early.
    left: Option<u64>,
    // Closed in this order.
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Read for Body {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (mut read, mut there) = (0, 0);
        // Asked for more than has arrived, Windows would wait until all of it is there. On a slow connection that looks like silence.
        // SAFETY: a plain question, with room for the answer.
        unsafe { WinHttpQueryDataAvailable(self.request.0, &mut there) }?;
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let is_asked = length > 0;
        let length = length.min(there);
        if length > 0 {
            // SAFETY: there is as much space as it is told, and nobody else uses it meanwhile.
            unsafe {
                WinHttpReadData(
                    self.request.0,
                    buffer.as_mut_ptr().cast(),
                    length,
                    &mut read,
                )
            }?;
        }
        self.left = self.left.map(|left| left.saturating_sub(read.into()));
        if read == 0 && is_asked && self.left.is_some_and(|left| left > 0) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(read as usize)
    }
}
