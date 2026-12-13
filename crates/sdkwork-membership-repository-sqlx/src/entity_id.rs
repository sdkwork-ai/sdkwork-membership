use std::sync::OnceLock;

use sdkwork_database_id::SnowflakeIdGenerator;

use crate::{AppMembershipEntityIdGenerator, AppMembershipResult};

/// Mints membership entity ids as snowflake numeric strings
/// (SUBJECT_ID_SPEC). The previous timestamp+sequence format
/// (`membership-{unix_seconds}-{counter:016x}`) produced prefixed
/// non-numeric ids that no int64 wire lane can represent. Node id
/// from `SDKWORK_MEMBERSHIP_SNOWFLAKE_NODE_ID` (0..=1023), distinct
/// per process when replicas share one database.
pub struct SnowflakeMembershipEntityIdGenerator {
    generator: SnowflakeIdGenerator,
}

impl std::fmt::Debug for SnowflakeMembershipEntityIdGenerator {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SnowflakeMembershipEntityIdGenerator")
            .field("node_id", &self.generator.node_id())
            .finish()
    }
}

impl Default for SnowflakeMembershipEntityIdGenerator {
    fn default() -> Self {
        let node_id = std::env::var("SDKWORK_MEMBERSHIP_SNOWFLAKE_NODE_ID")
            .ok()
            .and_then(|value| value.trim().parse::<u16>().ok())
            .filter(|node_id| *node_id <= 1023)
            .unwrap_or(15);
        Self {
            generator: SnowflakeIdGenerator::new(node_id)
                .expect("membership snowflake node id must be valid (0..=1023)"),
        }
    }
}

impl AppMembershipEntityIdGenerator for SnowflakeMembershipEntityIdGenerator {
    fn generate_entity_id(&self) -> AppMembershipResult<String> {
        loop {
            match self.generator.generate() {
                Ok(id) if id > 0 => return Ok(id.to_string()),
                Ok(_) => continue,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }
}

/// Process-wide minting for repository-internal rows (change logs,
/// revocations, refund receipts) whose ids never pass through the
/// route-level generator. Same node space as
/// [`SnowflakeMembershipEntityIdGenerator`].
pub(crate) fn next_snowflake_id() -> String {
    static GENERATOR: OnceLock<SnowflakeMembershipEntityIdGenerator> = OnceLock::new();
    GENERATOR
        .get_or_init(|| SnowflakeMembershipEntityIdGenerator::default())
        .generate_entity_id()
        .expect("membership snowflake generation must succeed")
}

/// BIGINT-column variant of [`next_snowflake_id`].
pub(crate) fn next_snowflake_i64() -> i64 {
    next_snowflake_id()
        .parse()
        .expect("snowflake id must fit i64")
}
