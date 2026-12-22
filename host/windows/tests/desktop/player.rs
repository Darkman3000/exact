//! Read and invoke the drawn controls from a separate Windows process.
use super::{find_window, isolated, process, until};
use windows::Win32::{
    Foundation::*,
    System::{Com::*, Threading::*},
    UI::{Accessibility::*, WindowsAndMessaging::*},
};
use windows_core::{Result, BSTR};

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_player_invokes_speed_without_starting_audio() -> Result<()> {
    let desktop = isolated::enter()?;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = exercise(desktop.as_ref());
        CoUninitialize();
        result
    }
}

unsafe fn exercise(desktop: &windows_core::HSTRING) -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Sample.wav");
    std::fs::write(&file, [0; 8]).unwrap();
    let (process, pid) = process::start(
        desktop,
        env!("CARGO_BIN_EXE_exact-player"),
        &format!(r#""{}""#, file.display()),
    )?;
    let window = HWND(until("Player", || find_window(pid)));
    let client: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let root = client.ElementFromHandle(window)?;
    let button = |name: &str| -> Result<IUIAutomationElement> {
        let named = client.CreatePropertyCondition(UIA_NamePropertyId, &BSTR::from(name).into())?;
        let element = until(name, || root.FindFirst(TreeScope_Descendants, &named).ok());
        assert_eq!(element.CurrentProcessId()? as u32, pid);
        assert_eq!(element.CurrentControlType()?, UIA_ButtonControlTypeId);
        Ok(element)
    };
    let speed = button("Change speed. Normal")?;
    assert!(speed.CurrentIsKeyboardFocusable()?.as_bool());
    let bounds = speed.CurrentBoundingRectangle()?;
    assert!(bounds.left < bounds.right && bounds.top < bounds.bottom);
    let action: IUIAutomationInvokePattern = speed.GetCurrentPatternAs(UIA_InvokePatternId)?;
    action.Invoke()?;
    let faster = button("Change speed. 1.25 times")?;
    assert!(client.CompareElements(&speed, &faster)?.as_bool());
    assert_eq!(speed.CurrentName()?.to_string(), "Change speed. 1.25 times");
    button("Play")?;
    PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    assert_eq!(WaitForSingleObject(*process.0, 8000), WAIT_OBJECT_0);
    let mut status = 1;
    GetExitCodeProcess(*process.0, &mut status)?;
    assert_eq!(status, 0);
    assert!(action.Invoke().is_err());
    Ok(())
}
