//! Windows UTF-8 application manifest generator (`RT_MANIFEST`, id 1).

/// Generates a Windows application manifest enabling:
/// - Per-Monitor DPI Awareness v2
/// - Long paths (`longPathAware`)
/// - UTF-8 process code page (`activeCodePage`)
/// - Common Controls v6 visual styles
/// - `asInvoker` execution level (no UAC elevation prompt)
/// - Windows 7 through 11 compatibility GUIDs
pub fn build_windows_manifest(app_id: &str, version: &str, description: &str) -> String {
    let quad = version_quad(version);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity
      version="{quad}"
      processorArchitecture="*"
      name="{id}"
      type="win32"/>
  <description>{desc}</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
          type="win32"
          name="Microsoft.Windows.Common-Controls"
          version="6.0.0.0"
          processorArchitecture="*"
          publicKeyToken="6595b64144ccf1df"
          language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
      <supportedOS Id="{{1f676c76-80e1-4239-95bb-83d0f6d0da78}}"/>
      <supportedOS Id="{{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}}"/>
      <supportedOS Id="{{35138b9a-5d96-4fbd-8e2d-a2440225f93a}}"/>
    </application>
  </compatibility>
</assembly>
"#,
        id = xml_escape(app_id),
        desc = xml_escape(description),
    )
}

/// Converts a semver string into a four-component Windows `a.b.c.d` version quad.
pub fn version_quad(version: &str) -> String {
    let [a, b, c, d] = parse_version_quad(version);
    format!("{a}.{b}.{c}.{d}")
}

/// Parses a version string into `[major, minor, patch, build]`.
pub fn parse_version_quad(version: &str) -> [u16; 4] {
    let core = version
        .trim()
        .strip_prefix('v')
        .unwrap_or(version.trim())
        .split(['-', '+'])
        .next()
        .unwrap_or("0.0.0.0");
    let mut out = [0u16; 4];
    for (slot, part) in out.iter_mut().zip(core.split('.')) {
        *slot = part.parse::<u16>().unwrap_or(0);
    }
    out
}

/// Escapes XML special characters for attribute and element text.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
