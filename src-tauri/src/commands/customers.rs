use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::contacts::{ContactInput, ContactRef};
use crate::services::customers::{self, Customer, CustomerProfile};

#[tauri::command]
pub async fn customers_list(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    search: Option<String>,
    status: Option<String>,
) -> AppResult<Vec<Customer>> {
    customers::list(db.inner(), security.inner(), search, status).await
}

#[tauri::command]
pub async fn customer_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    customer_id: String,
) -> AppResult<CustomerProfile> {
    customers::get(db.inner(), security.inner(), &customer_id).await
}

#[tauri::command]
pub async fn customer_create(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    notes: Option<String>,
) -> AppResult<Customer> {
    customers::create(
        db.inner(),
        security.inner(),
        ContactInput {
            name,
            phone,
            address,
            notes,
        },
    )
    .await
}

#[tauri::command]
pub async fn customer_update(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    customer_id: String,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    notes: Option<String>,
) -> AppResult<Customer> {
    customers::update(
        db.inner(),
        security.inner(),
        &customer_id,
        ContactInput {
            name,
            phone,
            address,
            notes,
        },
    )
    .await
}

#[tauri::command]
pub async fn customer_duplicates(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    name: String,
    exclude_id: Option<String>,
) -> AppResult<Vec<ContactRef>> {
    customers::duplicates(db.inner(), security.inner(), &name, exclude_id.as_deref()).await
}

#[tauri::command]
pub async fn customer_archive(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    customer_id: String,
) -> AppResult<Customer> {
    customers::archive(db.inner(), security.inner(), &customer_id).await
}

#[tauri::command]
pub async fn customer_restore(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    customer_id: String,
) -> AppResult<Customer> {
    customers::restore(db.inner(), security.inner(), &customer_id).await
}
