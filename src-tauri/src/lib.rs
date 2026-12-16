mod commands;
pub mod db;
pub mod error;
mod repositories;
pub mod services;
mod settings;

use std::sync::Mutex;

use tauri::Manager;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use crate::services::auth::SecurityState;
use crate::services::crypto;
use crate::settings::AppPaths;

pub struct LogGuard(#[allow(dead_code)] Mutex<Option<WorkerGuard>>);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let paths = AppPaths::resolve(app.handle())?;

            let file_appender =
                tracing_appender::rolling::daily(&paths.logs_dir, "halaal-debt-manager.log");
            let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

            let filter =
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

            let registry = tracing_subscriber::registry().with(filter).with(
                tracing_subscriber::fmt::layer()
                    .with_writer(non_blocking)
                    .with_ansi(false),
            );

            #[cfg(debug_assertions)]
            let registry = registry.with(tracing_subscriber::fmt::layer());

            registry.init();

            tracing::info!("HALAAL Debt Manager started");

            let database_path = std::path::Path::new(&paths.data_dir).join("debt-manager.db");
            let database = tauri::async_runtime::block_on(db::Database::connect(&database_path))?;
            let master_key =
                tauri::async_runtime::block_on(crypto::initialize_security(&database))?;
            let security = SecurityState::new(master_key);

            app.manage(paths);
            app.manage(LogGuard(Mutex::new(Some(guard))));
            app.manage(database);
            app.manage(security);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::get_app_info,
            commands::auth::auth_status,
            commands::auth::auth_activity,
            commands::auth::auth_setup,
            commands::auth::auth_unlock,
            commands::auth::auth_lock,
            commands::auth::auth_change_password,
            commands::auth::auth_reset_with_recovery,
            commands::auth::auth_change_display_name,
            commands::company::company_get,
            commands::company::company_update,
            commands::company::company_set_logo,
            commands::company::company_remove_logo,
            commands::dashboard::dashboard_summary,
            commands::reports::report_get,
            commands::reports::report_export_csv,
            commands::reports::report_export_excel,
            commands::reports::report_save_pdf,
            commands::customers::customers_list,
            commands::customers::customer_get,
            commands::customers::customer_create,
            commands::customers::customer_update,
            commands::customers::customer_duplicates,
            commands::customers::customer_archive,
            commands::customers::customer_restore,
            commands::guarantors::guarantors_list,
            commands::guarantors::guarantor_get,
            commands::guarantors::guarantor_create,
            commands::guarantors::guarantor_update,
            commands::guarantors::guarantor_archive,
            commands::guarantors::guarantor_restore,
            commands::debts::debts_list,
            commands::debts::debt_get,
            commands::debts::debt_create,
            commands::debts::debt_update,
            commands::debts::debt_correct_original,
            commands::debts::debt_increase,
            commands::debts::debt_decrease,
            commands::debts::debt_cancel,
            commands::payments::payments_list,
            commands::payments::payment_get,
            commands::payments::payment_suggest_allocations,
            commands::payments::payment_record,
            commands::payments::payment_reverse,
            commands::receipts::receipt_get,
            commands::receipts::receipt_print,
            commands::imports::import_inspect,
            commands::imports::import_preview,
            commands::imports::import_commit,
            commands::imports::import_list,
            commands::imports::import_get,
            commands::imports::import_save_error_report,
        ])
        .run(tauri::generate_context!())
        .expect("error while running HALAAL Debt Manager");
}
