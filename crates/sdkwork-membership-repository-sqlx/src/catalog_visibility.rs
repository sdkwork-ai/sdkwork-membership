//! Schema capability detection for independently deployable storefront catalogs.
//! DDL belongs to reviewed migrations only; request-time code never changes schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VisibilitySchema {
    Pending,
    Enabled,
    Program,
    ProgramAndAdmin,
}
impl VisibilitySchema {
    pub(crate) async fn for_current_schema(pool: &sqlx::PgPool) -> Result<Self, sqlx::Error> {
        let enabled: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = to_regclass('membership_plan') AND attname = 'visible_on_storefront' AND attnum > 0 AND NOT attisdropped)"
        ).fetch_one(pool).await?;
        let programs: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = to_regclass('membership_catalog_visibility') AND attname = 'visible' AND attnum > 0 AND NOT attisdropped)"
        ).fetch_one(pool).await?;
        Ok(match (enabled, programs) {
            (true, true) => Self::Enabled,
            (true, false) => Self::Program,
            (false, true) => Self::ProgramAndAdmin,
            _ => Self::Pending,
        })
    }
}
