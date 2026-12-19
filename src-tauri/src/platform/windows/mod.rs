//! Real screens and windows. Everything here only compiles on Windows.

pub mod displays;

use ::windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

use super::{PlatformError, Result};

/// While it lives, this thread sees real pixels, whatever the scale of each screen.
struct RealPixels(DPI_AWARENESS_CONTEXT);

impl RealPixels {
    fn new() -> Self {
        // SAFETY: it only changes how this thread measures.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for RealPixels {
    fn drop(&mut self) {
        // SAFETY: it puts back the value `new` received.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

/// Windows calls can block, so they run outside the threads that keep the app alive.
async fn on_windows<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let task = tokio::task::spawn_blocking(move || {
        let _pixels = RealPixels::new();
        work()
    });
    task.await.unwrap_or_else(|_| Err(PlatformError::Other("Ocurrió un error inesperado en la app.".into())))
}

/// Text in a fixed buffer, up to the first zero.
fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}
