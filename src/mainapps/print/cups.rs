//! Read-only macOS replacement for the Win16 spooler queue provider.
//! The two ABI records match the macOS SDK's cups/cups.h cups_dest_t and
//! cups_job_t. No print, cancel, pause or job mutation symbols are linked.
use super::{Job, Queue};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr,
};

#[repr(C)]
struct Destination {
    name: *const c_char,
    instance: *const c_char,
    is_default: c_int,
    option_count: c_int,
    options: *const c_void,
}
#[repr(C)]
struct CupsJob {
    id: c_int,
    dest: *const c_char,
    title: *const c_char,
    user: *const c_char,
    format: *const c_char,
    state: c_int,
    size: c_int,
    priority: c_int,
    completed: libc::time_t,
    created: libc::time_t,
    processing: libc::time_t,
}
#[link(name = "cups")]
unsafe extern "C" {
    fn cupsGetDests(dests: *mut *mut Destination) -> c_int;
    fn cupsFreeDests(count: c_int, dests: *mut Destination);
    fn cupsGetOption(name: *const c_char, count: c_int, options: *const c_void) -> *const c_char;
    fn cupsGetJobs(
        jobs: *mut *mut CupsJob,
        name: *const c_char,
        mine: c_int,
        which: c_int,
    ) -> c_int;
    fn cupsFreeJobs(count: c_int, jobs: *mut CupsJob);
}

unsafe fn string(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: All callers pass pointers supplied by libCUPS while their
    // owning destination/job list is alive. Each copy owns its bytes.
    unsafe { CStr::from_ptr(value) }
        .to_string_lossy()
        .into_owned()
}

pub(super) fn queues() -> Result<Vec<Queue>, String> {
    let mut queues = Vec::new();
    let mut dests = ptr::null_mut();
    let mut jobs = ptr::null_mut();
    // SAFETY: CUPS allocates both arrays, reporting their counts by return
    // value. Do not create a slice from a zero-length or null allocation.
    // Free both arrays before reporting results to the UI thread.
    unsafe {
        let n = cupsGetDests(&mut dests);
        if n < 0 || (n != 0 && dests.is_null()) {
            return Err("Unable to read the printer list.".into());
        }
        if n > 0 {
            for d in std::slice::from_raw_parts(dests, n as usize) {
                if d.name.is_null() || !d.instance.is_null() {
                    continue;
                }
                let name = string(d.name);
                let state = string(cupsGetOption(
                    c"printer-state".as_ptr(),
                    d.option_count,
                    d.options,
                ));
                queues.push(Queue {
                    name,
                    state: match state.as_str() {
                        "4" => "Printing",
                        "5" => "Paused",
                        _ => "Idle",
                    },
                    jobs: vec![],
                });
            }
            cupsFreeDests(n, dests)
        }
        // Request active jobs for this user on all installed queues.
        let nj = cupsGetJobs(&mut jobs, ptr::null(), 1, 0);
        if nj < 0 || (nj != 0 && jobs.is_null()) {
            return Err("Unable to read active print jobs.".into());
        }
        if nj > 0 {
            for j in std::slice::from_raw_parts(jobs, nj as usize) {
                let dest = string(j.dest);
                if let Some(q) = queues.iter_mut().find(|q| q.name == dest) {
                    q.jobs.push(Job {
                        title: string(j.title),
                        size: j.size.max(0) as u32,
                        created: j.created,
                        state: j.state,
                    });
                }
            }
            cupsFreeJobs(nj, jobs);
        }
    }
    Ok(queues)
}
