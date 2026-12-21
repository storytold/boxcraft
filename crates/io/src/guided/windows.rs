//! Windows Setup answer file on a second disc.
//!
//! Installed Windows 11 build 26300.9457; nothing else was tried. It is not in RECIPES: the
//! media has no pinned digest, so the user confirms the file. See docs/GUIDED-SETUP.md.
use super::{Account, MARKER, boot_modes, private_dir, seed_iso, validate};
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zeroize::Zeroizing;

/// Microsoft's published Windows 11 minimums. The engine refuses less.
pub const CPUS: u16 = 2;
pub const MEMORY_MIB: u32 = 4096;
pub const DISK_GIB: u32 = 64;

pub fn requirements() -> String {
    format!(
        "Windows guided setup needs x86-64, {CPUS} CPUs, {MEMORY_MIB} MiB memory, a {DISK_GIB} GiB disk or larger, and either BIOS or UEFI with Secure Boot and a TPM 2.0 device."
    )
}

pub struct Answers<'a> {
    pub account: Account<'a>,
    /// Image name inside the installer, such as "Windows 11 Pro". None lets Setup ask.
    pub edition: Option<&'a str>,
    /// Written only when the user typed one. None leaves the key empty, as "I don't have a product key" does.
    pub product_key: Option<&'a str>,
    /// The user accepted the Microsoft licence terms. Without it Setup shows them.
    pub accept_license: bool,
    /// The user confirmed media that BoxCraft cannot check against a pinned digest.
    pub unverified_media: bool,
}

/// What guided Windows setup does that the user must read before it starts. With "uefi" the machine
/// has UEFI with Secure Boot firmware and a TPM, so Setup runs its own checks.
pub fn notice(uefi: bool) -> String {
    let checks = if uefi {
        "This machine has UEFI with Secure Boot firmware and a TPM 2.0 device, so Windows Setup runs its own checks and the answer file skips none of them. BoxCraft presses a key once at the disc's \"Press any key to boot from CD or DVD\" prompt."
    } else {
        "This machine starts with BIOS, without Secure Boot, and guided setup runs without a TPM, so the answer file tells Windows Setup to skip its TPM 2.0 and Secure Boot checks."
    };
    format!(
        "{checks} Windows Setup accepts no password hash: the password is written as typed to an answer disc held in memory, which is removed once the installer has opened it. Without a product key Windows is installed without one and is not activated. Setup runs offline and powers the machine off when the new account has signed in."
    )
}

pub const UNVERIFIED: &str = "BoxCraft cannot verify a Windows image. Compare its SHA-256 with the value Microsoft publishes, then confirm that you trust this file.";

const COMPONENT: &str =
    r#"processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS""#;
const LOCALE: &str = "<InputLocale>en-US</InputLocale><SystemLocale>en-US</SystemLocale><UILanguage>en-US</UILanguage><UserLocale>en-US</UserLocale>";

/// Renders autounattend.xml for a guest with one blank disk: one MBR partition and Setup's TPM and
/// Secure Boot checks skipped for BIOS, or a GPT layout and no check skipped for UEFI. Windows Setup
/// accepts no password hash, so the result holds the password and belongs in private memory only.
pub fn autounattend(answers: &Answers, uefi: bool) -> Result<String, String> {
    let Account { user, hostname, password } = answers.account;
    validate(user, hostname, password)?;
    if ["administrator", "guest", "defaultaccount", "wdagutilityaccount", "system"].contains(&user) {
        return Err("Choose a username that Windows does not reserve.".into());
    }
    if hostname.len() > 15 || hostname.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Windows computer names have at most 15 characters and are not all digits.".into());
    }
    if password.len() > 127 || password.trim() != password {
        return Err("Windows passwords have at most 127 characters and no space at either end.".into());
    }
    let edition = match answers.edition {
        Some(name)
            if (1..=64).contains(&name.len())
                && name.trim() == name
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ') =>
        {
            format!(
                r#"<InstallFrom><MetaData wcm:action="add"><Key>/IMAGE/NAME</Key><Value>{name}</Value></MetaData></InstallFrom>"#
            )
        }
        Some(_) => return Err("Type the edition as Setup names it, such as Windows 11 Pro.".into()),
        None => String::new(),
    };
    let key = match answers.product_key {
        Some(key)
            if key.len() == 29
                && key.split('-').count() == 5
                && key.split('-').all(|part| part.len() == 5 && part.bytes().all(|b| b.is_ascii_alphanumeric())) =>
        {
            format!("<ProductKey><Key>{key}</Key><WillShowUI>OnError</WillShowUI></ProductKey>")
        }
        Some(_) => return Err("A product key has five groups of five letters or digits.".into()),
        // With no ProductKey element, build 26300 media stops at Setup's Product key page. An empty
        // one is the answer "I don't have a product key": Setup goes on and Windows is not activated.
        None => "<ProductKey><Key></Key><WillShowUI>OnError</WillShowUI></ProductKey>".into(),
    };
    let (eula, hide_eula) = if answers.accept_license {
        ("<AcceptEula>true</AcceptEula>", "<HideEULAPage>true</HideEULAPage>")
    } else {
        ("", "")
    };
    let password = Zeroizing::new(craft_xml::esc(password).to_string());
    let password = password.as_str();
    // A BIOS guest has no Secure Boot and guided setup gives it no TPM, so Windows 11 Setup would
    // refuse it. LabConfig is the setup switch for that; Windows 10 and Server ignore it.
    let bypass: String = ["TPM", "SecureBoot"]
        .iter()
        .enumerate()
        .map(|(order, check)| {
            format!(
                r#"<RunSynchronousCommand wcm:action="add"><Order>{}</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v Bypass{check}Check /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>"#,
                order + 1
            )
        })
        .collect();
    let bypass = if uefi { String::new() } else { format!("<RunSynchronous>{bypass}</RunSynchronous>") };
    // Microsoft's documented UEFI layout: an EFI system partition, the reserved partition, then Windows.
    let (create, modify, windows) = if uefi {
        (
            r#"<CreatePartition wcm:action="add"><Order>1</Order><Type>EFI</Type><Size>260</Size></CreatePartition><CreatePartition wcm:action="add"><Order>2</Order><Type>MSR</Type><Size>16</Size></CreatePartition><CreatePartition wcm:action="add"><Order>3</Order><Type>Primary</Type><Extend>true</Extend></CreatePartition>"#,
            r#"<ModifyPartition wcm:action="add"><Order>1</Order><PartitionID>1</PartitionID><Format>FAT32</Format><Label>System</Label></ModifyPartition><ModifyPartition wcm:action="add"><Order>2</Order><PartitionID>3</PartitionID><Format>NTFS</Format><Label>Windows</Label></ModifyPartition>"#,
            3,
        )
    } else {
        (
            r#"<CreatePartition wcm:action="add"><Order>1</Order><Type>Primary</Type><Extend>true</Extend></CreatePartition>"#,
            r#"<ModifyPartition wcm:action="add"><Order>1</Order><PartitionID>1</PartitionID><Format>NTFS</Format><Label>Windows</Label><Active>true</Active></ModifyPartition>"#,
            1,
        )
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
<settings pass="windowsPE">
<component name="Microsoft-Windows-International-Core-WinPE" {COMPONENT}>
<SetupUILanguage><UILanguage>en-US</UILanguage></SetupUILanguage>{LOCALE}
</component>
<component name="Microsoft-Windows-Setup" {COMPONENT}>
{bypass}
<DiskConfiguration><WillShowUI>OnError</WillShowUI>
<Disk wcm:action="add"><DiskID>0</DiskID><WillWipeDisk>true</WillWipeDisk>
<CreatePartitions>{create}</CreatePartitions>
<ModifyPartitions>{modify}</ModifyPartitions>
</Disk></DiskConfiguration>
<ImageInstall><OSImage>{edition}<InstallTo><DiskID>0</DiskID><PartitionID>{windows}</PartitionID></InstallTo></OSImage></ImageInstall>
<UserData>{key}{eula}</UserData>
</component>
</settings>
<settings pass="specialize">
<component name="Microsoft-Windows-Shell-Setup" {COMPONENT}>
<ComputerName>{hostname}</ComputerName><TimeZone>UTC</TimeZone>
</component>
</settings>
<settings pass="oobeSystem">
<component name="Microsoft-Windows-International-Core" {COMPONENT}>{LOCALE}</component>
<component name="Microsoft-Windows-Shell-Setup" {COMPONENT}>
<OOBE>{hide_eula}<HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE><ProtectYourPC>3</ProtectYourPC></OOBE>
<UserAccounts><LocalAccounts><LocalAccount wcm:action="add"><Name>{user}</Name><Group>Administrators</Group><Password><Value>{password}</Value><PlainText>true</PlainText></Password></LocalAccount></LocalAccounts></UserAccounts>
<AutoLogon><Enabled>true</Enabled><LogonCount>1</LogonCount><Username>{user}</Username><Password><Value>{password}</Value><PlainText>true</PlainText></Password></AutoLogon>
<FirstLogonCommands><SynchronousCommand wcm:action="add"><Order>1</Order><CommandLine>reg add "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon" /v AutoAdminLogon /t REG_SZ /d 0 /f</CommandLine></SynchronousCommand><SynchronousCommand wcm:action="add"><Order>2</Order><CommandLine>cmd /c "echo {MARKER}&gt;COM1 &amp; shutdown /s /t 0"</CommandLine></SynchronousCommand></FirstLogonCommands>
</component>
</settings>
</unattend>
"#
    ))
}

/// Owns the answer disc. Drop after QEMU opens it, or on abort. No Debug or Serialize on purpose.
pub struct Prepared {
    pub seed: PathBuf,
    _answers: TempDir,
}

/// The label and boot catalog say this is 64-bit English (United States) Microsoft media that
/// boots with BIOS, as stock media does beside UEFI. Evidence of fit, never of authenticity.
pub fn fits(iso: &Path) -> bool {
    let label = crate::volume_id(iso).ok().flatten().unwrap_or_default().to_ascii_uppercase();
    label.contains("X64FRE") && label.contains("EN-US") && boot_modes(iso).is_some_and(|modes| modes.bios)
}

/// The file's SHA-256, for the user to compare with the value Microsoft publishes.
pub fn sha256(iso: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(iso)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        // read() may return Interrupted, which io::copy used to retry.
        let count = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(count) => count,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hash.update(&buf[..count]);
    }
    Ok(crate::catalog::hex(&hash.finalize()))
}

/// Windows media has no pinned digest, so nothing here calls it verified. The label and boot
/// catalog are read as evidence that the answer file fits, and the user must confirm the file.
pub fn prepare(iso: &Path, answers: &Answers, uefi: bool) -> Result<Prepared, String> {
    let text = Zeroizing::new(autounattend(answers, uefi)?);
    if !fits(iso) || (uefi && !boot_modes(iso).is_some_and(|modes| modes.uefi)) {
        return Err("Guided Windows setup needs stock 64-bit English (United States) Microsoft media that boots with BIOS and UEFI. Choose manual install for other media.".into());
    }
    if !answers.unverified_media {
        return Err(UNVERIFIED.into());
    }
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("Guided install currently requires Linux x86-64.".into());
    }
    let answers = private_dir("/dev/shm")?;
    let seed = seed_iso(answers.path(), "BOXCRAFT", &[("autounattend.xml", text.as_bytes())])?;
    Ok(Prepared { seed, _answers: answers })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "a<b>&\"c' test";
    fn parsed(text: &str) -> craft_xml::El {
        const NS: craft_xml::Canonical<'static> =
            craft_xml::Canonical::new(&[("u", "urn:schemas-microsoft-com:unattend")]);
        craft_xml::Options::canonical(&NS).strict().parse(text.as_bytes()).unwrap()
    }
    fn answers<'a>() -> Answers<'a> {
        Answers {
            account: Account { user: "tester", hostname: "lab", password: PASSWORD },
            edition: None,
            product_key: None,
            accept_license: false,
            unverified_media: false,
        }
    }

    #[test]
    fn answer_file_creates_the_account_on_disk_zero_and_reports_completion() {
        let text = autounattend(&answers(), false).unwrap();
        assert!(parsed(&text).is("u:unattend"));
        for part in [
            "<Name>tester</Name><Group>Administrators</Group>",
            "<Username>tester</Username>",
            "<ComputerName>lab</ComputerName>",
            "<Value>a&lt;b&gt;&amp;\"c' test</Value><PlainText>true</PlainText>",
            "<LogonCount>1</LogonCount>",
            "echo BOXCRAFT_INSTALLED&gt;COM1 &amp; shutdown /s /t 0",
            // Without this the first start from disk signed in with no password, seen on build 26300.
            r#"<Order>1</Order><CommandLine>reg add "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon" /v AutoAdminLogon /t REG_SZ /d 0 /f</CommandLine>"#,
            "<InstallTo><DiskID>0</DiskID><PartitionID>1</PartitionID></InstallTo>",
            "BypassTPMCheck",
        ] {
            assert!(text.contains(part), "{part}");
        }
        // Exactly one disk is touched, and nothing the user did not supply is answered for them.
        assert_eq!(text.matches("<DiskID>").count(), 2);
        assert_eq!(text.matches("<DiskID>0</DiskID>").count(), 2);
        for absent in ["AcceptEula", "HideEULAPage", "InstallFrom", PASSWORD] {
            assert!(!text.contains(absent), "{absent}");
        }
        // No key is ever supplied for the user: the element is there and empty.
        assert!(
            text.contains("<UserData><ProductKey><Key></Key><WillShowUI>OnError</WillShowUI></ProductKey></UserData>")
        );
    }

    #[test]
    fn a_uefi_guest_gets_a_gpt_layout_and_no_check_is_skipped() {
        let text = autounattend(&answers(), true).unwrap();
        assert!(parsed(&text).is("u:unattend"));
        for part in [
            "<Order>1</Order><Type>EFI</Type><Size>260</Size>",
            "<Order>2</Order><Type>MSR</Type><Size>16</Size>",
            "<Order>3</Order><Type>Primary</Type><Extend>true</Extend>",
            "<PartitionID>1</PartitionID><Format>FAT32</Format>",
            "<PartitionID>3</PartitionID><Format>NTFS</Format>",
            "<InstallTo><DiskID>0</DiskID><PartitionID>3</PartitionID></InstallTo>",
            "echo BOXCRAFT_INSTALLED&gt;COM1 &amp; shutdown /s /t 0",
        ] {
            assert!(text.contains(part), "{part}");
        }
        for absent in ["LabConfig", "Bypass", "RunSynchronous", "<Active>", PASSWORD] {
            assert!(!text.contains(absent), "{absent}");
        }
        assert_eq!(text.matches("<DiskID>0</DiskID>").count(), 2);
        // The review says which of the two happens, and never both.
        assert!(notice(true).contains("skips none") && !notice(true).contains("to skip its"));
        assert!(notice(false).contains("to skip its TPM 2.0") && !notice(false).contains("skips none"));
    }

    #[test]
    fn edition_key_and_licence_appear_only_as_supplied() {
        let key = "ABCDE-12345-FGHIJ-67890-KLMNO";
        let chosen =
            Answers { edition: Some("Windows 11 Pro"), product_key: Some(key), accept_license: true, ..answers() };
        let text = autounattend(&chosen, false).unwrap();
        parsed(&text);
        assert!(text.contains("<Key>/IMAGE/NAME</Key><Value>Windows 11 Pro</Value>"));
        assert!(text.contains(&format!("<ProductKey><Key>{key}</Key>")));
        assert!(text.contains("<AcceptEula>true</AcceptEula>") && text.contains("<HideEULAPage>true</HideEULAPage>"));
        for edition in ["", " Pro", "Pro</Value>", "Pro\n"] {
            assert!(autounattend(&Answers { edition: Some(edition), ..answers() }, false).is_err());
        }
        for key in ["", "ABCDE", "ABCDE-12345-FGHIJ-67890-KLMN<", "ABCDE-12345-FGHIJ-67890-KLMNOP"] {
            assert!(autounattend(&Answers { product_key: Some(key), ..answers() }, true).is_err());
        }
        for (user, host) in
            [("administrator", "lab"), ("guest", "lab"), ("tester", "sixteen-letters-x"), ("tester", "123")]
        {
            let account = Account { user, hostname: host, password: PASSWORD };
            assert!(autounattend(&Answers { account, ..answers() }, false).is_err());
        }
    }

    #[test]
    fn media_is_read_but_never_called_verified() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("installer.iso");
        let image = |label: &[u8], bootable: bool| {
            let mut image = vec![0; 24 * 2048];
            image[16 * 2048..16 * 2048 + 7].copy_from_slice(b"\x01CD001\x01");
            image[16 * 2048 + 40..16 * 2048 + 40 + label.len()].copy_from_slice(label);
            image[17 * 2048..17 * 2048 + 30].copy_from_slice(b"\0CD001\x01EL TORITO SPECIFICATION");
            image[17 * 2048 + 71] = 19;
            let catalog = &mut image[19 * 2048..];
            catalog[0] = 1;
            catalog[28..32].copy_from_slice(&[0xaa, 0x55, 0x55, 0xaa]);
            catalog[32] = if bootable { 0x88 } else { 0 };
            catalog[38] = 4;
            catalog[40] = 20;
            std::fs::write(&path, image).unwrap();
        };
        let confirmed = Answers { unverified_media: true, ..answers() };
        for (label, bootable) in [
            (&b"DEBIAN 13.8.0 AMD64 N"[..], true),
            (b"CCCOMA_A64FRE_EN-US_DV9", true),
            (b"CCCOMA_X64FRE_DE-DE_DV9", true),
            (b"CCCOMA_X64FRE_EN-US_DV9", false),
        ] {
            image(label, bootable);
            assert!(matches!(prepare(&path, &confirmed, false), Err(e) if e.contains("stock 64-bit")));
        }
        image(b"CCCOMA_X64FRE_EN-US_DV9", true);
        // A recognizable label is evidence only. Without the user's confirmation nothing is staged.
        assert!(fits(&path));
        assert!(matches!(prepare(&path, &answers(), false), Err(e) if e == UNVERIFIED));
        // This synthetic disc has a BIOS boot entry only, so the UEFI install refuses it.
        assert!(matches!(prepare(&path, &confirmed, true), Err(e) if e.contains("BIOS and UEFI")));
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(sha256(&path).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(super::super::recipe_for(&path).is_none());
    }
}
