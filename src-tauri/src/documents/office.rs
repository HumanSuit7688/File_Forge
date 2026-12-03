use super::{Engine, Format, Plan};
use crate::{domain::Problem, filesystem, process};
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use url::Url;

const PROFILE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry">
  <item oor:path="/org.openoffice.Office.Common/Security/Scripting">
    <prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="DisableActiveContent" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="DisablePythonRuntime" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="DisableOLEAutomation" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="BlockUntrustedRefererLinks" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop>
  </item>
  <item oor:path="/org.openoffice.Office.Writer/Content/Update">
    <prop oor:name="Link" oor:op="fuse"><value>2</value></prop>
    <prop oor:name="Field" oor:op="fuse"><value>false</value></prop>
    <prop oor:name="Chart" oor:op="fuse"><value>false</value></prop>
  </item>
  <item oor:path="/org.openoffice.Office.Calc/Content/Update">
    <prop oor:name="Link" oor:op="fuse"><value>1</value></prop>
  </item>
  <item oor:path="/org.openoffice.Inet/Settings">
    <prop oor:name="ooInetProxyType" oor:op="fuse"><value>2</value></prop>
    <prop oor:name="ooInetHTTPProxyName" oor:op="fuse"><value>127.0.0.1</value></prop>
    <prop oor:name="ooInetHTTPProxyPort" oor:op="fuse"><value>1</value></prop>
    <prop oor:name="ooInetHTTPSProxyName" oor:op="fuse"><value>127.0.0.1</value></prop>
    <prop oor:name="ooInetHTTPSProxyPort" oor:op="fuse"><value>1</value></prop>
  </item>
</oor:items>"#;

pub(crate) fn headless_args(root: &Path) -> Result<Vec<OsString>, Problem> {
    let profile = root.join("profile");
    let user = profile.join("user");
    fs::create_dir_all(&user).map_err(|_| filesystem::write_error())?;
    fs::write(user.join("registrymodifications.xcu"), PROFILE)
        .map_err(|_| filesystem::write_error())?;
    let uri = Url::from_directory_path(&profile).map_err(|_| filesystem::write_error())?;
    Ok(vec![
        format!("-env:UserInstallation={uri}").into(),
        "--headless".into(),
        "--nologo".into(),
        "--nodefault".into(),
        "--norestore".into(),
        "--nofirststartwizard".into(),
    ])
}

pub fn run(
    plan: &Plan,
    root: &Path,
    output: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<(), Problem> {
    let input = root.join(format!("input.{}", plan.source_format.extension()));
    if plan.source_format == Format::Txt {
        let text = fs::read_to_string(&plan.source).map_err(|_| super::formats::invalid())?;
        fs::write(&input, text.replace("\r\n", "\n")).map_err(|_| filesystem::write_error())?;
    } else {
        fs::copy(&plan.source, &input).map_err(|_| filesystem::write_error())?;
    }
    let filter = match plan.target {
        Format::Pdf => "pdf:writer_pdf_Export",
        Format::Docx => "docx:Office Open XML Text",
        Format::Odt => "odt:writer8",
        #[cfg(test)]
        Format::Doc => "doc:MS Word 97",
        _ => return Err(super::unsupported()),
    };
    let outdir = output.parent().ok_or_else(filesystem::write_error)?;
    let mut args = headless_args(root)?;
    if plan.source_format == Format::Txt {
        args.push("--infilter=Text (encoded):UTF8,LF,Courier New,ru-RU".into());
    }
    args.extend([
        "--convert-to".into(),
        filter.into(),
        "--outdir".into(),
        outdir.into(),
        input.into(),
    ]);
    let (code, output_text) =
        process::run(&plan.executable, &args, &Engine::Libreoffice.limits(), stop)?;
    let generated = outdir.join(format!("input.{}", plan.target.extension()));
    if code != 0 || !generated.is_file() {
        let reason = output_text.to_ascii_lowercase();
        return Err(if reason.contains("password") {
            Problem::new(
                "document_protected",
                "LibreOffice запросил пароль к документу.",
            )
        } else {
            Problem::new("office_failed", "LibreOffice не сформировал результат. Проверьте, открывается ли исходный документ.")
        });
    }
    fs::rename(generated, output).map_err(|_| filesystem::write_error())
}
