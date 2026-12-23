// The icon, the version and the manifest (no administrator, sharp on every screen, today's buttons) inside the .exe
fn main() {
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
