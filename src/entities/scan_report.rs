use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "scan_reports")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub route: String,
    pub error_rate: f64,
    pub p95_ms: f64,
    pub reason: String,
    pub created_at: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
