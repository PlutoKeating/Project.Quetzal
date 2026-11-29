#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! `quetzalcoatl-semantic` — 语义检索与按需零遥测端侧模型实验。
//!
//! 本 crate 不属于当前 GA 的默认用户链路；保留独立编译与测试，避免把未交付的语义能力
//! 误写进正式产品，也避免未来重启端侧推理时丢失模型包、嵌入版本与遥测双杀实现。

pub mod hybrid_search;
pub mod ort_loader;
