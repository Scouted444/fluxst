//! Android entry point: android-activity calls `android_main` once the
//! NativeActivity starts.

use winit::platform::android::activity::AndroidApp;

#[no_mangle]
fn android_main(app: AndroidApp) {
    fluxst::run_android(app);
}
