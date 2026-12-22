#[derive(Clone)]
pub struct AndroidAppWaker;

impl AndroidAppWaker {
    pub fn wake(&self) {}
}

pub struct AndroidApp;

impl AndroidApp {
    pub fn create_waker(&self) -> AndroidAppWaker {
        AndroidAppWaker
    }

    pub fn activity_as_ptr(&self) -> *mut std::ffi::c_void {
        std::ptr::null_mut()
    }
}
