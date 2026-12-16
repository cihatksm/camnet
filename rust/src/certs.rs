use crate::util::get_lan_ips;
use std::fs;
use std::path::Path;

/// getUserMedia on phones only works in a secure context (HTTPS).
/// On first run, generates a self-signed certificate covering the local IPs.
pub fn ensure_certs(data_dir: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
    let cert_dir = data_dir.join("certs");
    let key_file = cert_dir.join("key.pem");
    let cert_file = cert_dir.join("cert.pem");

    if key_file.exists() && cert_file.exists() {
        let key = fs::read(&key_file).map_err(|e| e.to_string())?;
        let cert = fs::read(&cert_file).map_err(|e| e.to_string())?;
        return Ok((key, cert));
    }

    fs::create_dir_all(&cert_dir).map_err(|e| e.to_string())?;

    let mut names: Vec<String> = vec!["localhost".into(), "127.0.0.1".into()];
    for ip in get_lan_ips() {
        if !names.contains(&ip) {
            names.push(ip);
        }
    }

    let mut params = rcgen::CertificateParams::new(names)
        .map_err(|e| format!("certificate params: {e}"))?;
    params.distinguished_name.push(
        rcgen::DnType::CommonName,
        rcgen::DnValue::Utf8String("CamNet Local".into()),
    );
    params.not_before = rcgen::date_time_ymd(2024, 1, 1);
    params.not_after = rcgen::date_time_ymd(2044, 1, 1);
    params.is_ca = rcgen::IsCa::NoCa;
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::DigitalSignature,
        rcgen::KeyUsagePurpose::KeyEncipherment,
    ];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];

    let key_pair = rcgen::KeyPair::generate().map_err(|e| format!("key generation: {e}"))?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| format!("certificate generation: {e}"))?;

    let key_pem = key_pair.serialize_pem();
    let cert_pem = cert.pem();

    fs::write(&key_file, &key_pem).map_err(|e| e.to_string())?;
    fs::write(&cert_file, &cert_pem).map_err(|e| e.to_string())?;

    Ok((key_pem.into_bytes(), cert_pem.into_bytes()))
}
