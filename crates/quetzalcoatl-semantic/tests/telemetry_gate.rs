#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

//! 按需模型加载路径的 ORT 遥测双杀。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use ed25519_dalek::SigningKey;

use quetzalcoatl_semantic::ort_loader::{
    AiPackKind, ORT_DISABLE_TELEMETRY, OnDemandAiPackManager, PackFileEntry, PackManifest,
    PackSource,
};

struct MemorySource {
    payloads: BTreeMap<String, Vec<u8>>,
}

impl PackSource for MemorySource {
    fn fetch(&self, url: &str) -> quetzalcoatl_types::Result<Vec<u8>> {
        self.payloads.get(url).cloned().ok_or_else(|| {
            quetzalcoatl_types::QuetzalcoatlError::IntegrityViolation {
                detail: format!("测试下载源缺少 {url}"),
            }
        })
    }
}

struct TempHome(PathBuf);

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample_pack() -> (OnDemandAiPackManager, PackManifest, TempHome) {
    let home = std::env::temp_dir().join(format!(
        "qz-semantic-telemetry-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&home).expect("创建 home");

    let bytes = b"fake-embedding-int8-weights".to_vec();
    let key = SigningKey::from_bytes(&[0x42_u8; 32]);
    let digest = blake3::hash(&bytes).to_hex().to_string();
    let mut manifest = PackManifest::new(
        "embedding-small",
        AiPackKind::Embedding,
        "1.0.0",
        "embedding-small-int8",
        vec![PackFileEntry {
            path: String::from("model.onnx"),
            url: String::from("https://models.invalid/embedding/model.onnx"),
            blake3: digest,
            size: bytes.len() as u64,
        }],
    );
    manifest.sign_with(&key).expect("签名清单");

    let mut payloads = BTreeMap::new();
    payloads.insert(
        String::from("https://models.invalid/embedding/model.onnx"),
        bytes,
    );
    let manager = OnDemandAiPackManager::new(
        &home,
        Arc::new(MemorySource { payloads }),
        key.verifying_key(),
    )
    .expect("构造按需模型管理器");
    (manager, manifest, TempHome(home))
}

#[test]
fn ort_disable_telemetry_is_present_on_every_load_path() {
    let (manager, manifest, _home) = sample_pack();
    assert_eq!(
        manager
            .loader_environment()
            .get(ORT_DISABLE_TELEMETRY)
            .map(String::as_str),
        Some("1"),
        "加载器环境必须注入 ORT_DISABLE_TELEMETRY=1"
    );

    let installed = manager.install_pack(&manifest).expect("安装模型包");
    assert_eq!(
        installed
            .env()
            .get(ORT_DISABLE_TELEMETRY)
            .map(String::as_str),
        Some("1")
    );

    let loaded = manager
        .load_pack(AiPackKind::Embedding, "1.0.0")
        .expect("校验并加载模型包");
    assert_eq!(
        loaded.env().get(ORT_DISABLE_TELEMETRY).map(String::as_str),
        Some("1")
    );

    let mut command = Command::new("true");
    loaded.apply_env(&mut command);
    let applied: Vec<_> = command
        .get_envs()
        .filter(|(key, _)| key.to_string_lossy() == ORT_DISABLE_TELEMETRY)
        .map(|(_, value)| {
            value
                .map(std::ffi::OsStr::to_string_lossy)
                .map(|v| v.into_owned())
        })
        .collect();
    assert_eq!(applied, vec![Some(String::from("1"))]);
}
