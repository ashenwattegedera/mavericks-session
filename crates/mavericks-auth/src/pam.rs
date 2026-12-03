use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_CONV_ERR: c_int = 19;

#[repr(C)]
struct PamHandle {
    _unused: [u8; 0],
}

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type ConvFn = unsafe extern "C" fn(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int;

#[repr(C)]
struct PamConv {
    conv: Option<ConvFn>,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service_name: *const c_char,
        user: *const c_char,
        pam_conversation: *const PamConv,
        pamh: *mut *mut PamHandle,
    ) -> c_int;
    fn pam_authenticate(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_acct_mgmt(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_end(pamh: *mut PamHandle, pam_status: c_int) -> c_int;
    fn pam_strerror(pamh: *mut PamHandle, errnum: c_int) -> *const c_char;
}

unsafe extern "C" fn password_conv(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int {
    if num_msg <= 0 || msg.is_null() || resp.is_null() || appdata_ptr.is_null() {
        return PAM_CONV_ERR;
    }

    let count = num_msg as usize;
    let responses =
        unsafe { libc::calloc(count, std::mem::size_of::<PamResponse>()) }.cast::<PamResponse>();
    if responses.is_null() {
        return PAM_CONV_ERR;
    }

    let c_password = appdata_ptr.cast::<c_char>();

    for idx in 0..count {
        let m_ptr = unsafe { *msg.add(idx) };
        if m_ptr.is_null() {
            unsafe { free_responses(responses, idx) };
            return PAM_CONV_ERR;
        }
        let style = unsafe { (*m_ptr).msg_style };
        match style {
            PAM_PROMPT_ECHO_OFF => {
                let dup = unsafe { libc::strdup(c_password) };
                if dup.is_null() {
                    unsafe { free_responses(responses, idx) };
                    return PAM_CONV_ERR;
                }
                unsafe {
                    (*responses.add(idx)).resp = dup;
                    (*responses.add(idx)).resp_retcode = 0;
                }
            }
            PAM_PROMPT_ECHO_ON | PAM_ERROR_MSG | PAM_TEXT_INFO => unsafe {
                (*responses.add(idx)).resp = ptr::null_mut();
                (*responses.add(idx)).resp_retcode = 0;
            },
            _ => {
                unsafe { free_responses(responses, idx) };
                return PAM_CONV_ERR;
            }
        }
    }

    unsafe { *resp = responses };
    PAM_SUCCESS
}

unsafe fn free_responses(responses: *mut PamResponse, count: usize) {
    for idx in 0..count {
        let ptr_resp = unsafe { (*responses.add(idx)).resp };
        if !ptr_resp.is_null() {
            unsafe { libc::free(ptr_resp.cast::<c_void>()) };
        }
    }
    unsafe { libc::free(responses.cast::<c_void>()) };
}

/// Authenticates `(username, password)` against the given PAM `service`.
pub fn authenticate_pam(service: &str, username: &str, password: &str) -> Result<(), String> {
    let c_service = CString::new(service).map_err(|_| "invalid service".to_string())?;
    let c_user = CString::new(username).map_err(|_| "invalid username".to_string())?;
    let c_pass = CString::new(password).map_err(|_| "invalid password".to_string())?;

    let conv = PamConv {
        conv: Some(password_conv),
        appdata_ptr: c_pass.as_ptr() as *mut c_void,
    };

    let mut pamh: *mut PamHandle = ptr::null_mut();
    let start_rc = unsafe { pam_start(c_service.as_ptr(), c_user.as_ptr(), &conv, &mut pamh) };
    if start_rc != PAM_SUCCESS || pamh.is_null() {
        return Err(format!("pam_start failed ({start_rc})"));
    }

    let auth_rc = unsafe { pam_authenticate(pamh, 0) };
    if auth_rc != PAM_SUCCESS {
        let msg = unsafe { pam_error_message(pamh, auth_rc) };
        unsafe { pam_end(pamh, auth_rc) };
        return Err(msg);
    }

    let acct_rc = unsafe { pam_acct_mgmt(pamh, 0) };
    if acct_rc != PAM_SUCCESS {
        let msg = unsafe { pam_error_message(pamh, acct_rc) };
        unsafe { pam_end(pamh, acct_rc) };
        return Err(msg);
    }

    unsafe { pam_end(pamh, PAM_SUCCESS) };
    Ok(())
}

unsafe fn pam_error_message(pamh: *mut PamHandle, rc: c_int) -> String {
    let raw = unsafe { pam_strerror(pamh, rc) };
    if raw.is_null() {
        return format!("PAM authentication failed ({rc})");
    }
    unsafe { CStr::from_ptr(raw) }
        .to_string_lossy()
        .into_owned()
}
