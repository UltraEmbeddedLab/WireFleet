use laravel::model::{BelongsToMany, Faker, IntoCreate, create, factory, join_row, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

#[model]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub members: BelongsToMany<User, Membership>,
}

#[join_row(table = "user_workspace")]
pub struct Membership {
    pub role: WorkspaceRole,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceRole {
    Owner,
    Admin,
    Member,
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace { name: fake.company() })
    }
}
