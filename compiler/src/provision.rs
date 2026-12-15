//! Signing an iOS app for a phone, as Xcode's automatic signing does, so that `uni run --ios`
//! needs nothing set up beyond signing in to Xcode once.
//!
//! A phone runs an app only with a provisioning profile that names the app's id, the phone and
//! a development certificate whose private key is in this Mac's keychain. `sign_for_device`:
//!
//! 1. finds the development identities in the keychain (`security find-identity`) and the team
//!    of each, the `OU` of its certificate's subject;
//! 2. looks for a profile Xcode already downloaded that fits (the app's id, exactly or by a
//!    wildcard, the phone, a certificate of one of those identities, not expired);
//! 3. if there is none, has Xcode make one: a project of one empty app with the id and the team
//!    (`pbxproj`) is built with `xcodebuild -allowProvisioningUpdates
//!    -allowProvisioningDeviceRegistration`, which registers the id and the phone with the team
//!    and downloads the profile, as clicking "Fix" in Xcode does. That project is kept in
//!    `~/.uni/cache/ios-signing`, and later runs find its profile in step 2;
//! 4. puts the profile in the app as `embedded.mobileprovision` and signs it with `codesign`,
//!    the profile's identity and its entitlements.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A certificate in the keychain that can sign apps for a phone, with its private key.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    /// The certificate's SHA-1, in capitals, which `codesign --sign` takes.
    pub hash: String,
    /// As `Apple Development: Jane Doe (AB12CD34EF)`.
    pub name: String,
    /// The certificate, base64 DER as in a profile's `DeveloperCertificates`.
    pub cert: String,
    /// The team the certificate belongs to: its subject's `OU`.
    pub team: String,
}

/// A provisioning profile, as much of it as choosing one needs.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub path: PathBuf,
    pub name: String,
    pub team: String,
    /// The entitlement `application-identifier`: `TEAM.ID`, or a wildcard as `TEAM.dev.example.*`.
    pub app_id: String,
    /// When it expires, as `2026-12-22T11:58:01Z`, which compares as text.
    pub expires: String,
    pub devices: Vec<String>,
    /// An enterprise profile, for any device.
    pub all_devices: bool,
    /// Base64 DER certificates.
    pub certs: Vec<String>,
}

impl Profile {
    /// How closely it fits the app id under its team: `None` when not at all, more when the
    /// wildcard is longer, most when exact.
    fn fits(&self, id: &str) -> Option<usize> {
        let pattern = self.app_id.strip_prefix(&format!("{}.", self.team))?;
        if pattern == id {
            return Some(usize::MAX);
        }
        let prefix = pattern.strip_suffix('*')?;
        if id.starts_with(prefix) {
            Some(prefix.len())
        } else {
            None
        }
    }
}

/// The profile and identity to sign an app with, the best of `profiles`: one for the id under
/// `team` (any team when `None`), on the phone `udid`, with a certificate of `identities`,
/// expiring after `now`. An exact id wins over a wildcard, and then the latest to expire.
pub fn choose<'a>(profiles: &'a [Profile], identities: &'a [Identity], id: &str, team: Option<&str>, udid: &str, now: &str) -> Option<(&'a Profile, &'a Identity)> {
    let mut best: Option<(usize, &Profile, &Identity)> = None;
    for p in profiles {
        if team.is_some_and(|t| t != p.team) || p.expires.as_str() <= now {
            continue;
        }
        if !p.all_devices && !p.devices.iter().any(|d| d.eq_ignore_ascii_case(udid)) {
            continue;
        }
        let Some(fit) = p.fits(id) else { continue };
        let Some(identity) = identities.iter().find(|i| i.team == p.team && p.certs.contains(&i.cert)) else { continue };
        let better = match best {
            None => true,
            Some((f, b, _)) => fit > f || (fit == f && p.expires > b.expires),
        };
        if better {
            best = Some((fit, p, identity));
        }
    }
    best.map(|(_, p, i)| (p, i))
}

/// The app id a phone build uses. A project that gives `[app] id` gets it as it is. The default,
/// `dev.uni.NAME`, would be the same in every Uni project of that name, and Apple lets one team
/// at a time register an id, so for a phone it is made the team's own: `dev.uni.NAME.TEAM`.
pub fn device_id(app: &crate::app::App, team: &str) -> String {
    if app.id_given {
        app.id.clone()
    } else {
        format!("{}.{}", app.id, team.to_ascii_lowercase())
    }
}

/// What `sign_for_device` did, for the line that says so.
pub struct Signed {
    pub id: String,
    pub team: String,
    pub identity: String,
    pub profile: String,
    /// Whether Xcode was asked for a new profile.
    pub made: bool,
}

/// Puts a profile in the app bundle at `bundle` and signs it for the phone `udid`. `pick_team`
/// chooses among several teams when neither `[app.ios] team` nor `UNI_IOS_TEAM` names one.
/// `set_id` writes the id to sign with into the bundle's `Info.plist` before it is signed, since
/// the id can depend on the team (`device_id`).
pub fn sign_for_device(app: &crate::app::App, bundle: &Path, udid: &str, pick_team: impl Fn(&[(String, String)]) -> Option<String>, set_id: impl Fn(&str) -> Result<(), String>) -> Result<Signed, String> {
    let identities = identities()?;
    if identities.is_empty() {
        return Err("no Apple Development certificate is in the keychain, and a phone runs only apps signed with one: open Xcode, sign in to your Apple account in Settings, Accounts, and choose Manage Certificates, +, Apple Development".into());
    }
    let team = match app.ios.team.clone().or_else(|| std::env::var("UNI_IOS_TEAM").ok().filter(|t| !t.is_empty())) {
        Some(t) => {
            if !identities.iter().any(|i| i.team == t) {
                return Err(format!("no Apple Development certificate of team {} is in the keychain: in Xcode's Settings, Accounts, choose that team, Manage Certificates, +, Apple Development", t));
            }
            Some(t)
        }
        None => {
            let mut teams: Vec<String> = identities.iter().map(|i| i.team.clone()).collect();
            teams.sort();
            teams.dedup();
            if teams.len() == 1 {
                Some(teams.remove(0))
            } else if app.id_given {
                // The id is known, so a profile already made for it decides the team.
                None
            } else {
                Some(choose_team(&teams, &pick_team)?)
            }
        }
    };
    let now = utc_now();
    let profiles = installed_profiles();
    let id = |t: &str| device_id(app, t);
    let mut team = team;
    let mut found = match &team {
        Some(t) => choose(&profiles, &identities, &id(t), Some(t), udid, &now).map(|(p, i)| (p.clone(), i.clone())),
        None => choose(&profiles, &identities, &app.id, None, udid, &now).map(|(p, i)| (p.clone(), i.clone())),
    };
    // With several teams, a profile made for this very id says which team the app is; a
    // wildcard one (a company's `TEAM.*`) does not, so a person is asked, and through a pipe
    // the wildcard is taken.
    if team.is_none() && found.as_ref().is_some_and(|(p, _)| p.fits(&app.id) != Some(usize::MAX)) {
        let mut teams: Vec<String> = identities.iter().map(|i| i.team.clone()).collect();
        teams.sort();
        teams.dedup();
        if let Ok(t) = choose_team(&teams, &pick_team) {
            found = choose(&profiles, &identities, &id(&t), Some(&t), udid, &now).map(|(p, i)| (p.clone(), i.clone()));
            team = Some(t);
        }
    }
    let (profile, identity, made) = match found {
        Some((p, i)) => (p, i, false),
        None => {
            let team = match team {
                Some(t) => t,
                None => {
                    let mut teams: Vec<String> = identities.iter().map(|i| i.team.clone()).collect();
                    teams.sort();
                    teams.dedup();
                    choose_team(&teams, &pick_team)?
                }
            };
            let p = make_profile(&id(&team), &team, udid)?;
            let Some(i) = identities.iter().find(|i| i.team == p.team && p.certs.contains(&i.cert)).cloned() else {
                return Err(format!("Xcode made the profile {} with a certificate that is not in this keychain; in Xcode's Settings, Accounts, choose team {}, Manage Certificates, +, Apple Development", p.name, team));
            };
            (p, i, true)
        }
    };
    let id = id(&profile.team);
    set_id(&id)?;
    std::fs::copy(&profile.path, bundle.join("embedded.mobileprovision")).map_err(|e| format!("cannot write {}: {}", bundle.join("embedded.mobileprovision").display(), e))?;
    let entitlements = plutil(&decoded(&profile.path)?, "Entitlements", "xml1").ok_or_else(|| format!("the profile {} has no entitlements", profile.path.display()))?;
    let entitlements = with_app_id(&entitlements, &format!("{}.{}", profile.team, id));
    let ent_path = std::env::temp_dir().join(format!("uni-entitlements-{}.plist", std::process::id()));
    std::fs::write(&ent_path, entitlements).map_err(|e| format!("cannot write {}: {}", ent_path.display(), e))?;
    let out = Command::new("codesign").args(["--force", "--sign", &identity.hash, "--entitlements"]).arg(&ent_path).args(["--timestamp=none", "--generate-entitlement-der"]).arg(bundle).output();
    let _ = std::fs::remove_file(&ent_path);
    match out {
        Ok(o) if o.status.success() => {}
        Ok(o) => return Err(format!("codesign could not sign {} as {}: {}", bundle.display(), identity.name, String::from_utf8_lossy(&o.stderr).trim())),
        Err(e) => return Err(format!("cannot run codesign: {}", e)),
    }
    Ok(Signed { id, team: profile.team.clone(), identity: identity.name, profile: profile.name, made })
}

/// One team of several: the one `pick` chooses (a person, at a terminal), or an error that
/// says how to name one.
fn choose_team(teams: &[String], pick: &impl Fn(&[(String, String)]) -> Option<String>) -> Result<String, String> {
    let names = team_names();
    let named: Vec<(String, String)> = teams.iter().map(|t| (t.clone(), names.iter().find(|(id, _)| id == t).map(|(_, n)| n.clone()).unwrap_or_default())).collect();
    if let Some(t) = pick(&named) {
        return Ok(t);
    }
    let list: Vec<String> = named.iter().map(|(t, n)| if n.is_empty() { t.clone() } else { format!("{} ({})", t, n) }).collect();
    Err(format!("the keychain has development certificates of {} teams, {}: name the one to sign with as `team = \"{}\"` under [app.ios] in uni.toml, or in UNI_IOS_TEAM", teams.len(), list.join(", "), teams[0]))
}

/// The entitlements of a profile with `application-identifier` set to `app_id`, which a
/// wildcard profile gives as `TEAM.*`.
pub fn with_app_id(entitlements: &str, app_id: &str) -> String {
    let key = "<key>application-identifier</key>";
    let Some(at) = entitlements.find(key) else { return entitlements.to_string() };
    let rest = &entitlements[at + key.len()..];
    let (Some(open), Some(close)) = (rest.find("<string>"), rest.find("</string>")) else { return entitlements.to_string() };
    if close < open {
        return entitlements.to_string();
    }
    let start = at + key.len() + open + "<string>".len();
    let end = at + key.len() + close;
    format!("{}{}{}", &entitlements[..start], app_id, &entitlements[end..])
}

/// The development identities in the keychain, from `security`.
fn identities() -> Result<Vec<Identity>, String> {
    let run = |args: &[&str]| -> Result<String, String> {
        let o = Command::new("security").args(args).output().map_err(|e| format!("cannot run security: {}", e))?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let valid = run(&["find-identity", "-v", "-p", "codesigning"])?;
    let mut certs = run(&["find-certificate", "-a", "-Z", "-p", "-c", "Apple Development"])?;
    certs.push_str(&run(&["find-certificate", "-a", "-Z", "-p", "-c", "iPhone Developer"])?);
    Ok(parse_identities(&valid, &certs))
}

/// `security find-identity -v -p codesigning` (`  1) HASH "NAME"`) and `security
/// find-certificate -a -Z -p` (`SHA-1 hash: HASH` before each PEM certificate) as identities:
/// those that are valid, for development, with a team.
pub fn parse_identities(valid: &str, certs: &str) -> Vec<Identity> {
    let mut pem: Vec<(String, String)> = vec![];
    let mut hash = None;
    let mut body: Option<String> = None;
    for line in certs.lines() {
        let line = line.trim();
        if let Some(h) = line.strip_prefix("SHA-1 hash: ") {
            hash = Some(h.trim().to_ascii_uppercase());
        } else if line == "-----BEGIN CERTIFICATE-----" {
            body = Some(String::new());
        } else if line == "-----END CERTIFICATE-----" {
            if let (Some(h), Some(b)) = (hash.take(), body.take()) {
                pem.push((h, b));
            }
        } else if let Some(b) = body.as_mut() {
            b.push_str(line);
        }
    }
    let mut out: Vec<Identity> = vec![];
    for line in valid.lines() {
        let line = line.trim();
        let Some((_, rest)) = line.split_once(") ") else { continue };
        let Some((hash, name)) = rest.split_once(' ') else { continue };
        let name = name.trim().trim_matches('"');
        if !(name.starts_with("Apple Development:") || name.starts_with("iPhone Developer:")) || out.iter().any(|i| i.hash == hash) {
            continue;
        }
        let Some((_, cert)) = pem.iter().find(|(h, _)| h == hash) else { continue };
        let Some(team) = base64(cert).and_then(|der| subject_team(&der)) else { continue };
        out.push(Identity { hash: hash.to_string(), name: name.to_string(), cert: cert.clone(), team });
    }
    out
}

/// The team of a certificate: the last organizational unit (OID 2.5.4.11) in it that is a team
/// id, ten capital letters and digits. The issuer comes before the subject, and Apple's issuers'
/// units (`G3`) are not team ids.
pub fn subject_team(der: &[u8]) -> Option<String> {
    let oid = [0x06, 0x03, 0x55, 0x04, 0x0B];
    let mut team = None;
    let mut i = 0;
    while i + oid.len() + 2 <= der.len() {
        if der[i..i + oid.len()] == oid {
            let tag = der[i + oid.len()];
            let len = der[i + oid.len() + 1] as usize;
            let start = i + oid.len() + 2;
            if matches!(tag, 0x0C | 0x13) && len < 0x80 && start + len <= der.len() {
                let text = String::from_utf8_lossy(&der[start..start + len]).to_string();
                if text.len() == 10 && text.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
                    team = Some(text);
                }
            }
        }
        i += 1;
    }
    team
}

/// Standard base64, ignoring whitespace; `None` when it is not base64.
pub fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// The folders Xcode keeps provisioning profiles in: Xcode 16's, and the one before.
fn profile_folders() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    vec![home.join("Library/Developer/Xcode/UserData/Provisioning Profiles"), home.join("Library/MobileDevice/Provisioning Profiles")]
}

fn installed_profiles() -> Vec<Profile> {
    let mut out = vec![];
    for dir in profile_folders() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "mobileprovision") {
                if let Ok(profile) = read_profile(&p) {
                    out.push(profile);
                }
            }
        }
    }
    out
}

/// A profile's property list, out of its CMS envelope, in a file of its own.
fn decoded(path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let out = std::env::temp_dir().join(format!("uni-{}-{}.plist", std::process::id(), name));
    let ok = Command::new("security").args(["cms", "-D", "-i"]).arg(path).arg("-o").arg(&out).output().is_ok_and(|o| o.status.success());
    if ok {
        Ok(out)
    } else {
        Err(format!("cannot read the provisioning profile {}", path.display()))
    }
}

/// One value of a property list, from `plutil -extract KEY FORMAT`.
fn plutil(plist: &Path, key: &str, format: &str) -> Option<String> {
    let o = Command::new("plutil").args(["-extract", key, format, "-o", "-"]).arg(plist).output().ok()?;
    if !o.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string())
}

pub fn read_profile(path: &Path) -> Result<Profile, String> {
    let plist = decoded(path)?;
    let get = |key: &str| plutil(&plist, key, "raw");
    let mut certs = vec![];
    while let Some(c) = get(&format!("DeveloperCertificates.{}", certs.len())) {
        certs.push(c);
    }
    let devices = plutil(&plist, "ProvisionedDevices", "json").and_then(|j| crate::json::parse(&j)).map(|j| j.items().iter().filter_map(|d| d.str().map(|s| s.to_string())).collect()).unwrap_or_default();
    let profile = Profile {
        path: path.to_path_buf(),
        name: get("Name").unwrap_or_default(),
        team: get("TeamIdentifier.0").unwrap_or_default(),
        app_id: get("Entitlements.application-identifier").unwrap_or_default(),
        expires: get("ExpirationDate").unwrap_or_default(),
        devices,
        all_devices: get("ProvisionsAllDevices").is_some_and(|v| v == "true"),
        certs,
    };
    let _ = std::fs::remove_file(&plist);
    Ok(profile)
}

/// The project of one empty app that `xcodebuild` provisions: a C `main`, the id, the team,
/// automatic signing.
pub fn pbxproj(id: &str, team: &str) -> String {
    format!(
        r#"// !$*UTF8*$!
{{
	archiveVersion = 1;
	classes = {{
	}};
	objectVersion = 56;
	objects = {{
		A0000000000000000000000B = {{isa = PBXBuildFile; fileRef = A0000000000000000000000F; }};
		A0000000000000000000000F = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.c; path = main.c; sourceTree = "<group>"; }};
		A0000000000000000000000A = {{isa = PBXFileReference; explicitFileType = wrapper.application; includeInIndex = 0; path = UniSign.app; sourceTree = BUILT_PRODUCTS_DIR; }};
		A00000000000000000000001 = {{isa = PBXGroup; children = (A0000000000000000000000F, A0000000000000000000000A); sourceTree = "<group>"; }};
		A00000000000000000000002 = {{isa = PBXSourcesBuildPhase; buildActionMask = 2147483647; files = (A0000000000000000000000B); runOnlyForDeploymentPostprocessing = 0; }};
		A00000000000000000000003 = {{isa = PBXNativeTarget; buildConfigurationList = A00000000000000000000005; buildPhases = (A00000000000000000000002); buildRules = (); dependencies = (); name = UniSign; productName = UniSign; productReference = A0000000000000000000000A; productType = "com.apple.product-type.application"; }};
		A00000000000000000000004 = {{isa = XCBuildConfiguration; buildSettings = {{
			CODE_SIGN_STYLE = Automatic;
			DEVELOPMENT_TEAM = {team};
			GENERATE_INFOPLIST_FILE = YES;
			INFOPLIST_KEY_UILaunchScreen_Generation = YES;
			IPHONEOS_DEPLOYMENT_TARGET = {ios};
			PRODUCT_BUNDLE_IDENTIFIER = "{id}";
			PRODUCT_NAME = UniSign;
			SDKROOT = iphoneos;
			TARGETED_DEVICE_FAMILY = "1,2";
		}}; name = Debug; }};
		A00000000000000000000005 = {{isa = XCConfigurationList; buildConfigurations = (A00000000000000000000004); defaultConfigurationName = Debug; }};
		A00000000000000000000006 = {{isa = XCBuildConfiguration; buildSettings = {{}}; name = Debug; }};
		A00000000000000000000007 = {{isa = XCConfigurationList; buildConfigurations = (A00000000000000000000006); defaultConfigurationName = Debug; }};
		A00000000000000000000008 = {{isa = PBXProject; attributes = {{TargetAttributes = {{A00000000000000000000003 = {{DevelopmentTeam = {team}; ProvisioningStyle = Automatic; }}; }}; }}; buildConfigurationList = A00000000000000000000007; compatibilityVersion = "Xcode 14.0"; mainGroup = A00000000000000000000001; projectDirPath = ""; projectRoot = ""; targets = (A00000000000000000000003); }};
	}};
	rootObject = A00000000000000000000008;
}}
"#,
        team = team,
        id = id,
        ios = crate::toolchain::IOS_VERSION
    )
}

/// Has Xcode register the id and the phone with the team and download a profile for them, by
/// building the empty app of `pbxproj`; the profile is the one in the app it built.
fn make_profile(id: &str, team: &str, udid: &str) -> Result<Profile, String> {
    let dir = crate::pkg::home().join("cache").join("ios-signing").join(format!("{}-{}", team, id));
    let project = dir.join("UniSign.xcodeproj");
    std::fs::create_dir_all(&project).map_err(|e| format!("cannot write {}: {}", project.display(), e))?;
    std::fs::write(dir.join("main.c"), "int main(void) { return 0; }\n").map_err(|e| format!("cannot write {}: {}", dir.display(), e))?;
    std::fs::write(project.join("project.pbxproj"), pbxproj(id, team)).map_err(|e| format!("cannot write {}: {}", project.display(), e))?;
    let spinner = crate::ui::Spinner::start(&format!("Asking Apple for a provisioning profile for {} on team {}", id, team));
    let out = Command::new("xcrun")
        .arg("xcodebuild")
        .arg("-project")
        .arg(&project)
        .args(["-target", "UniSign", "-configuration", "Debug", "-destination"])
        .arg(format!("id={}", udid))
        .args(["-allowProvisioningUpdates", "-allowProvisioningDeviceRegistration"])
        .arg(format!("SYMROOT={}", dir.join("build").display()))
        .arg(format!("OBJROOT={}", dir.join("obj").display()))
        .arg("build")
        .output();
    drop(spinner);
    let out = out.map_err(|e| format!("cannot run xcodebuild: {}", e))?;
    let built = dir.join("build/Debug-iphoneos/UniSign.app/embedded.mobileprovision");
    if !out.status.success() || !built.is_file() {
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        return Err(provisioning_error(&text, id, team));
    }
    read_profile(&built)
}

/// What xcodebuild said when it could not provision, with what to do about it.
pub fn provisioning_error(output: &str, id: &str, team: &str) -> String {
    let errors: Vec<&str> = output.lines().map(|l| l.trim()).filter(|l| l.starts_with("error:") || l.contains(": error:")).map(|l| l.split_once("error:").map(|(_, e)| e.trim()).unwrap_or(l)).collect();
    let said = if errors.is_empty() { "xcodebuild failed".to_string() } else { errors.join("; ") };
    let hint = if output.contains("No Account for Team") || output.contains("No Accounts") {
        format!("sign in to the Apple account of team {} in Xcode's Settings, Accounts", team)
    } else if output.contains("is not available") || output.contains("cannot be registered") {
        format!("another team has the id {}: give the app one of your own as `id` under [app] in uni.toml", id)
    } else if output.contains("maximum number of") {
        "a free team may register 10 app ids in 7 days: reuse an id, or wait".to_string()
    } else if output.contains("Developer Mode") {
        "turn on Developer Mode on the phone, in Settings, Privacy & Security".to_string()
    } else {
        "opening the project in Xcode shows the same error with more detail".to_string()
    };
    format!("Xcode could not make a provisioning profile for {} on team {}: {}; {}", id, team, said, hint)
}

/// The teams Xcode is signed in to, with their names: `defaults read com.apple.dt.Xcode`'s
/// `IDEProvisioningTeamByIdentifier`, an old-style property list of `teamID = …;` and
/// `teamName = "…";` lines.
fn team_names() -> Vec<(String, String)> {
    let Ok(o) = Command::new("defaults").args(["read", "com.apple.dt.Xcode", "IDEProvisioningTeamByIdentifier"]).output() else { return vec![] };
    parse_team_names(&String::from_utf8_lossy(&o.stdout))
}

pub fn parse_team_names(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let (mut id, mut name): (Option<String>, Option<String>) = (None, None);
    let value = |line: &str| line.split_once('=').map(|(_, v)| v.trim().trim_end_matches(';').trim().trim_matches('"').to_string());
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("teamID") {
            id = value(line);
        } else if line.starts_with("teamName") {
            name = value(line);
        } else if line.starts_with('}') {
            if let (Some(i), Some(n)) = (id.take(), name.take()) {
                if !out.iter().any(|(t, _)| *t == i) {
                    out.push((i, n));
                }
            }
        }
    }
    out
}

/// The time now in UTC, as `2026-12-15T09:30:00Z`.
pub fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    utc(secs)
}

pub fn utc(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Howard Hinnant's days-to-civil.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(team: &str, cert: &str) -> Identity {
        Identity { hash: format!("H{}", cert), name: format!("Apple Development: x ({})", team), cert: cert.into(), team: team.into() }
    }

    fn profile(team: &str, app_id: &str, expires: &str, devices: &[&str], certs: &[&str]) -> Profile {
        Profile { path: PathBuf::from(app_id), name: app_id.into(), team: team.into(), app_id: app_id.into(), expires: expires.into(), devices: devices.iter().map(|d| d.to_string()).collect(), all_devices: false, certs: certs.iter().map(|c| c.to_string()).collect() }
    }

    #[test]
    fn the_closest_profile_is_chosen() {
        let ids = [identity("AAAAAAAAAA", "c1"), identity("BBBBBBBBBB", "c2")];
        let now = "2026-12-15T00:00:00Z";
        let profiles = [
            profile("AAAAAAAAAA", "AAAAAAAAAA.*", "2027-06-01T00:00:00Z", &["phone"], &["c1"]),
            profile("AAAAAAAAAA", "AAAAAAAAAA.dev.example.*", "2027-01-01T00:00:00Z", &["phone"], &["c1"]),
            profile("AAAAAAAAAA", "AAAAAAAAAA.dev.example.notes", "2026-12-01T00:00:00Z", &["phone"], &["c1"]),
            profile("BBBBBBBBBB", "BBBBBBBBBB.dev.example.notes", "2027-01-01T00:00:00Z", &["other"], &["c2"]),
            profile("BBBBBBBBBB", "BBBBBBBBBB.dev.example.notes", "2027-01-01T00:00:00Z", &["phone"], &["c3"]),
        ];
        // The exact one has expired, the team B ones lack the phone or the certificate: the
        // longer wildcard wins.
        let (p, i) = choose(&profiles, &ids, "dev.example.notes", None, "phone", now).unwrap();
        assert_eq!((p.app_id.as_str(), i.cert.as_str()), ("AAAAAAAAAA.dev.example.*", "c1"));
        assert_eq!(choose(&profiles, &ids, "org.other.app", None, "phone", now).unwrap().0.app_id, "AAAAAAAAAA.*");
        assert!(choose(&profiles, &ids, "dev.example.notes", Some("BBBBBBBBBB"), "phone", now).is_none());
        assert!(choose(&profiles, &ids, "dev.example.notes", None, "PHONE", now).is_some(), "UDIDs compare without case");
        assert!(choose(&profiles, &ids, "dev.example.notes", None, "tablet", now).is_none());
    }

    #[test]
    fn an_exact_profile_beats_a_later_wildcard() {
        let ids = [identity("AAAAAAAAAA", "c1")];
        let profiles = [profile("AAAAAAAAAA", "AAAAAAAAAA.*", "2028-01-01T00:00:00Z", &["p"], &["c1"]), profile("AAAAAAAAAA", "AAAAAAAAAA.dev.x.y", "2027-01-01T00:00:00Z", &["p"], &["c1"])];
        assert_eq!(choose(&profiles, &ids, "dev.x.y", None, "p", "2026-01-01T00:00:00Z").unwrap().0.app_id, "AAAAAAAAAA.dev.x.y");
    }

    #[test]
    fn a_wildcard_profile_is_signed_with_the_apps_own_id() {
        let e = "<dict>\n\t<key>application-identifier</key>\n\t<string>AB12CD34EF.*</string>\n\t<key>keychain-access-groups</key>\n\t<array>\n\t\t<string>AB12CD34EF.*</string>\n\t</array>\n</dict>";
        let got = with_app_id(e, "AB12CD34EF.dev.example.notes");
        assert!(got.contains("<key>application-identifier</key>\n\t<string>AB12CD34EF.dev.example.notes</string>"), "{}", got);
        assert!(got.contains("<string>AB12CD34EF.*</string>\n\t</array>"), "the keychain group stays: {}", got);
        assert_eq!(with_app_id("<dict/>", "X.y"), "<dict/>");
    }

    #[test]
    fn identities_are_read_from_security() {
        // A certificate whose issuer has the unit "G3" and whose subject has the team.
        let mut der = vec![0x30, 0x00];
        for (unit, tag) in [("G3", 0x13u8), ("AB12CD34EF", 0x13u8)] {
            der.extend([0x06, 0x03, 0x55, 0x04, 0x0B, tag, unit.len() as u8]);
            der.extend(unit.as_bytes());
        }
        let b64 = encode(&der);
        let valid = "  1) 1111111111111111111111111111111111111111 \"Apple Development: Jane Doe (ZZZZZZZZZZ)\"\n  2) 2222222222222222222222222222222222222222 \"Developer ID Application: Jane (AB12CD34EF)\"\n     2 valid identities found\n";
        let certs = format!("SHA-256 hash: 99\nSHA-1 hash: 1111111111111111111111111111111111111111\n-----BEGIN CERTIFICATE-----\n{}\n{}\n-----END CERTIFICATE-----\nSHA-1 hash: 3333333333333333333333333333333333333333\n-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", &b64[..8], &b64[8..], b64);
        let got = parse_identities(valid, &certs);
        assert_eq!(got.len(), 1, "{:?}", got);
        assert_eq!(got[0].team, "AB12CD34EF");
        assert_eq!(got[0].cert, b64);
        assert_eq!(got[0].name, "Apple Development: Jane Doe (ZZZZZZZZZZ)");
    }

    fn encode(b: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for chunk in b.chunks(3) {
            let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                s.push(if k <= chunk.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
            }
        }
        s
    }

    #[test]
    fn base64_round_trips() {
        for text in ["", "a", "ab", "abc", "abcd", "\u{0}\u{ff}x"] {
            assert_eq!(base64(&encode(text.as_bytes())).unwrap(), text.as_bytes());
        }
        assert!(base64("not*base64").is_none());
    }

    #[test]
    fn xcode_team_names_are_read() {
        let text = "{\n    \"30D7\" =     (\n                {\n            isFreeProvisioningTeam = 0;\n            teamID = L6ZNKC94SQ;\n            teamName = \"OnRamp Digital Holdings, Inc.\";\n            teamType = Company;\n        },\n                {\n            isFreeProvisioningTeam = 1;\n            teamID = W6ZRD2H9RX;\n            teamName = \"Jane Doe (Personal Team)\";\n            teamType = \"Personal Team\";\n        }\n    );\n}\n";
        assert_eq!(parse_team_names(text), vec![("L6ZNKC94SQ".to_string(), "OnRamp Digital Holdings, Inc.".to_string()), ("W6ZRD2H9RX".to_string(), "Jane Doe (Personal Team)".to_string())]);
    }

    #[test]
    fn dates_are_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc(1_797_241_081), "2026-12-14T09:38:01Z");
        assert_eq!(utc(1_830_297_600), "2028-01-01T00:00:00Z");
    }

    #[test]
    fn the_project_names_the_id_and_team() {
        let p = pbxproj("dev.example.notes", "AB12CD34EF");
        assert!(p.contains("PRODUCT_BUNDLE_IDENTIFIER = \"dev.example.notes\";"));
        assert_eq!(p.matches("AB12CD34EF").count(), 2);
        assert_eq!(p.matches('{').count(), p.matches('}').count());
    }

    #[test]
    fn provisioning_errors_say_what_to_do() {
        let e = provisioning_error("error: An App ID with Identifier 'dev.uni.hello' is not available. Please enter a different string. (in target 'UniSign')", "dev.uni.hello", "AB12CD34EF");
        assert!(e.contains("An App ID with Identifier 'dev.uni.hello' is not available") && e.contains("`id` under [app]"), "{}", e);
        assert!(provisioning_error("error: No Account for Team \"X\"", "a.b", "X").contains("sign in"));
    }
}
