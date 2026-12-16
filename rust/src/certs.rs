use crate::util::get_lan_ips;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use time::{Duration, OffsetDateTime};

const LEAF_VALID_DAYS: i64 = 365;
const LEAF_RENEW_AFTER_DAYS: i64 = 300;
const CA_VALID_DAYS: i64 = 3650;

pub struct Certs {
    pub key: Vec<u8>,
    pub cert: Vec<u8>,
    #[allow(dead_code)]
    pub ca: Vec<u8>,
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(out, "{:02x}", b);
    }
    out
}

fn san_names() -> Vec<String> {
    let mut names = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    for ip in get_lan_ips() {
        if !names.contains(&ip) {
            names.push(ip);
        }
    }
    if let Ok(host) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        let host = host.trim().trim_end_matches('.').to_lowercase();
        if !host.is_empty()
            && host.len() <= 63
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !names.contains(&host)
        {
            names.push(host);
        }
    }
    names
}

fn write_ca(cert_dir: &Path) -> Result<(String, String), String> {
    let ca_pem_file = cert_dir.join("ca.pem");
    let ca_key_file = cert_dir.join("ca.key");
    let _ = fs::remove_file(&ca_pem_file);
    let _ = fs::remove_file(&ca_key_file);
    // Leaf was signed by an older CA; force re-issue as well.
    let _ = fs::remove_file(cert_dir.join("cert.pem"));
    let _ = fs::remove_file(cert_dir.join("key.pem"));

    let now = OffsetDateTime::now_utc();
    let mut params = CertificateParams::new(Vec::<String>::new())
        .map_err(|e| format!("certificate params: {e}"))?;
    params.distinguished_name.push(DnType::CommonName, "CamNet Local CA");
    params
        .distinguished_name
        .push(DnType::OrganizationName, "CamNet");
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
    ];
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(CA_VALID_DAYS);

    let key_pair = KeyPair::generate().map_err(|e| format!("CA key generation: {e}"))?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| format!("CA certificate generation: {e}"))?;

    let ca_key_pem = key_pair.serialize_pem();
    let ca_cert_pem = cert.pem();
    let ca_cert_der = cert.der().to_vec();

    fs::write(&ca_key_file, &ca_key_pem).map_err(|e| e.to_string())?;
    fs::write(&ca_pem_file, &ca_cert_pem).map_err(|e| e.to_string())?;
    fs::write(cert_dir.join("ca.der"), &ca_cert_der).map_err(|e| e.to_string())?;
    Ok((ca_cert_pem, ca_key_pem))
}

fn load_or_create_ca(cert_dir: &Path) -> Result<(String, String), String> {
    let ca_pem_file = cert_dir.join("ca.pem");
    let ca_key_file = cert_dir.join("ca.key");
    let ca_der_file = cert_dir.join("ca.der");
    if ca_pem_file.exists() && ca_key_file.exists() && ca_der_file.exists() {
        let cert_pem = fs::read_to_string(&ca_pem_file).map_err(|e| e.to_string())?;
        let key_pem = fs::read_to_string(&ca_key_file).map_err(|e| e.to_string())?;
        let key_pair = KeyPair::from_pem(&key_pem)
            .map_err(|e| format!("CA key parse: {e}"))?;
        let _ = Issuer::from_ca_cert_pem(&cert_pem, key_pair)
            .map_err(|e| format!("CA certificate parse: {e}"))?;
        Ok((cert_pem, key_pem))
    } else {
        write_ca(cert_dir)
    }
}

fn issue_leaf(
    cert_dir: &Path,
    ca_cert_pem: &str,
    ca_key_pem: &str,
    names: &[String],
) -> Result<Certs, String> {
    let ca_key = KeyPair::from_pem(ca_key_pem).map_err(|e| format!("CA key parse: {e}"))?;
    let issuer = Issuer::from_ca_cert_pem(ca_cert_pem, ca_key)
        .map_err(|e| format!("CA certificate parse: {e}"))?;

    let now = OffsetDateTime::now_utc();
    let mut params = CertificateParams::new(names.to_vec())
        .map_err(|e| format!("certificate params: {e}"))?;
    params.distinguished_name.push(
        DnType::CommonName,
        rcgen::DnValue::Utf8String("CamNet Local".into()),
    );
    params
        .distinguished_name
        .push(DnType::OrganizationName, "CamNet");
    params.use_authority_key_identifier_extension = true;
    params.is_ca = IsCa::NoCa;
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(LEAF_VALID_DAYS);

    let key_pair = KeyPair::generate().map_err(|e| format!("key generation: {e}"))?;
    let cert = params
        .signed_by(&key_pair, &issuer)
        .map_err(|e| format!("certificate generation: {e}"))?;

    let key_pem = key_pair.serialize_pem();
    let cert_pem = cert.pem();

    fs::write(cert_dir.join("key.pem"), &key_pem).map_err(|e| e.to_string())?;
    fs::write(cert_dir.join("cert.pem"), &cert_pem).map_err(|e| e.to_string())?;
    fs::write(cert_dir.join("san.txt"), format!("{}\n", names.join("\n")))
        .map_err(|e| e.to_string())?;
    fs::write(
        cert_dir.join("issued.txt"),
        now.unix_timestamp().to_string(),
    )
    .map_err(|e| e.to_string())?;

    Ok(Certs {
        key: key_pem.into_bytes(),
        cert: cert_pem.into_bytes(),
        ca: ca_cert_pem.as_bytes().to_vec(),
    })
}

fn leaf_needs_renewal(cert_dir: &Path, names: &[String]) -> bool {
    if !cert_dir.join("cert.pem").exists() || !cert_dir.join("key.pem").exists() {
        return true;
    }
    let san_ok = fs::read_to_string(cert_dir.join("san.txt"))
        .map(|s| s == format!("{}\n", names.join("\n")))
        .unwrap_or(false);
    if !san_ok {
        return true;
    }
    let issued = fs::read_to_string(cert_dir.join("issued.txt"))
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok());
    match issued {
        Some(at) => {
            let age = OffsetDateTime::now_utc().unix_timestamp() - at;
            age < 0 || age > LEAF_RENEW_AFTER_DAYS * 86400
        }
        None => true,
    }
}

/// getUserMedia on phones only works in a secure context (HTTPS).
/// Creates a local CamNet CA (kept on disk) and issues a leaf certificate
/// covering localhost and the current LAN addresses. The CA stays the same
/// across leaf renewals, so a device that trusted it once stays trusted.
pub fn ensure_certs(data_dir: &Path) -> Result<Certs, String> {
    let cert_dir = data_dir.join("certs");
    fs::create_dir_all(&cert_dir).map_err(|e| e.to_string())?;

    let (ca_cert_pem, ca_key_pem) = load_or_create_ca(&cert_dir)?;
    let names = san_names();

    let leaf_ok = !leaf_needs_renewal(&cert_dir, &names);
    if leaf_ok {
        let key = fs::read(cert_dir.join("key.pem")).map_err(|e| e.to_string())?;
        let cert = fs::read(cert_dir.join("cert.pem")).map_err(|e| e.to_string())?;
        return Ok(Certs {
            key,
            cert,
            ca: ca_cert_pem.into_bytes(),
        });
    }

    issue_leaf(&cert_dir, &ca_cert_pem, &ca_key_pem, &names)
}

pub fn ca_der_bytes(data_dir: &Path) -> Result<Vec<u8>, String> {
    let _ = ensure_certs(data_dir)?;
    let der_file = data_dir.join("certs").join("ca.der");
    fs::read(&der_file).map_err(|e| e.to_string())
}

/// Adds the CamNet local CA to the current Windows user's Trusted Root store.
/// No administrator rights are required (`certutil -user`).
pub fn trust_ca_for_user(data_dir: &Path) -> Result<bool, String> {
    let certs = ensure_certs(data_dir)?;
    let cert_dir = data_dir.join("certs");
    let ca_file = cert_dir.join("ca.pem");
    let marker = cert_dir.join("ca-trusted.sha256");
    let hash = sha256_hex(&certs.ca);
    if fs::read_to_string(&marker)
        .map(|s| s.trim() == hash)
        .unwrap_or(false)
    {
        return Ok(false);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let path = ca_file.to_string_lossy().to_string();
        let output = Command::new("certutil.exe")
            .args(["-addstore", "-user", "-f", "Root", &path])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Could not run certutil: {}", e))?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let detail = if detail.is_empty() {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            } else {
                detail
            };
            return Err(format!(
                "Could not add the CamNet CA to the Windows trust store (certutil exit {}){}",
                output.status.code().unwrap_or(-1),
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(": {}", detail)
                }
            ));
        }
        let _ = fs::write(&marker, &hash);
        Ok(true)
    }

    #[cfg(not(windows))]
    {
        let _ = ca_file;
        let _ = hash;
        Err("Automatic certificate trust is only supported on Windows.".into())
    }
}
