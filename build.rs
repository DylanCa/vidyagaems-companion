// lang/*.json for src/lang.rs. The icon, the version and the manifest (no administrator, sharp on every screen, today's buttons) inside the .exe
fn main() {
    println!("cargo:rerun-if-changed=lang");
    let mut files: Vec<_> = std::fs::read_dir("lang").expect("lang").map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    let langs = files.iter().map(|p| {
        let file = std::fs::read_to_string(p).unwrap();
        let name = serde_json::from_str::<serde_json::Value>(&file).unwrap_or_else(|e| panic!("{}: {e}", p.display()))["language"]["name"].as_str().expect("its name").to_string();
        format!("({:?}, {name:?}, {file:?})", p.file_stem().unwrap().to_str().unwrap())
    });
    let all: Vec<String> = [r#"("en", "English", "{}")"#.to_string()].into_iter().chain(langs).collect();
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("langs.rs"), format!("pub const LANGS: [(&str, &str, &str); {}] = [{}];", all.len(), all.join(", "))).unwrap();

    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/icon.ico", "1").set("ProductName", "Vidyagaems Helper").set("FileDescription", "Vidyagaems Helper").set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, system</dpiAwareness></windowsSettings></application>
</assembly>"#,
    );
    r.compile().expect("the icon and manifest");
}
