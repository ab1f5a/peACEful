use crate::paths;
use std::path::Path;
use windows::{
    core::{Interface, BSTR, VARIANT},
    Win32::{
        Foundation::VARIANT_FALSE,
        System::{Com::*, TaskScheduler::*},
    },
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

unsafe fn task(mode: Option<bool>) -> Result<bool> {
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let _guard = Apartment;
    let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
    let empty = VARIANT::default();
    service.Connect(&empty, &empty, &empty, &empty)?;
    let folder = service.GetFolder(&BSTR::from("\\"))?;
    let account = service.ConnectedUser()?.to_string();
    let domain = service.ConnectedDomain()?.to_string();
    let name = BSTR::from(format!("peACEful - {domain} - {account}").as_str());
    match mode {
        None => return Ok(folder.GetTask(&name)?.Enabled()?.as_bool()),
        Some(false) => {
            folder.DeleteTask(&name, 0)?;
            return Ok(false);
        }
        Some(true) => (),
    }
    let exe = paths::installed()?;
    let current = std::env::current_exe()?;
    if !same_path(&exe, &current) {
        paths::write_exe(&exe, &std::fs::read(current)?)?;
    }
    let user = BSTR::from(
        if domain.is_empty() {
            account
        } else {
            format!("{domain}\\{account}")
        }
        .as_str(),
    );
    let def = build_task(&service, &user, &exe)?;
    folder.RegisterTaskDefinition(
        &name,
        &def,
        TASK_CREATE_OR_UPDATE.0,
        &VARIANT::from(user),
        &empty,
        TASK_LOGON_INTERACTIVE_TOKEN,
        &empty,
    )?;
    Ok(true)
}
fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}
pub fn portable() -> bool {
    paths::installed()
        .and_then(|p| std::env::current_exe().map(|exe| !same_path(&p, &exe)))
        .unwrap_or(true)
}
pub fn enabled() -> bool {
    unsafe { task(None).unwrap_or(false) }
}
pub fn set(value: bool) -> Result<bool> {
    unsafe { task(Some(value)) }
}

unsafe fn build_task(service: &ITaskService, user: &BSTR, exe: &Path) -> Result<ITaskDefinition> {
    let def = service.NewTask(0)?;
    let principal = def.Principal()?;
    principal.SetUserId(user)?;
    principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
    principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;
    let settings = def.Settings()?;
    settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
    settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
    settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
    settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
    let trigger: ILogonTrigger = def.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()?;
    trigger.SetUserId(user)?;
    let action: IExecAction = def.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
    action.SetPath(&BSTR::from(exe.to_string_lossy().as_ref()))?;
    action.SetWorkingDirectory(&BSTR::from(
        exe.parent().unwrap().to_string_lossy().as_ref(),
    ))?;

    Ok(def)
}

#[test]
#[ignore = "requires Task Scheduler service, does not register a task"]
fn inspect_definition() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _guard = Apartment;
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let account = service.ConnectedUser()?;
        let domain = service.ConnectedDomain()?;
        let user = BSTR::from(format!("{domain}\\{account}").as_str());
        let exe = paths::installed()?;
        let def = build_task(&service, &user, &exe)?;
        let mut xml = BSTR::new();
        def.XmlText(&mut xml)?;
        let xml = xml.to_string();
        for field in [
            "<LogonTrigger>",
            "HighestAvailable",
            "InteractiveToken",
            "PT0S",
            exe.to_str().unwrap(),
        ] {
            assert!(xml.contains(field), "missing {field}");
        }
    }
    Ok(())
}
