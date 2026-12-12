use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::customers;
use sqlx::SqliteConnection;
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [9u8; 32];

async fn test_database() -> (TempDir, Database) {
    let temp_dir = tempfile::tempdir().expect("create temporary directory");
    let path = temp_dir.path().join("test.db");
    let database = Database::connect(&path)
        .await
        .expect("connect test database");
    (temp_dir, database)
}

fn security_state() -> SecurityState {
    SecurityState::new(TEST_KEY.to_vec())
}

async fn setup_admin(database: &Database, state: &SecurityState) {
    auth::setup(
        database,
        state,
        "correct-horse-battery".to_string(),
        "Owner".to_string(),
    )
    .await
    .expect("set up administrator");
}

fn input(name: &str) -> ContactInput {
    ContactInput {
        name: name.to_string(),
        phone: None,
        address: None,
        notes: None,
    }
}

async fn audit_actions(database: &Database) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM activity_logs ORDER BY created_at, rowid")
        .fetch_all(database.pool())
        .await
        .expect("read audit actions")
}

async fn seed_debt(
    database: &Database,
    customer_id: &str,
    debt_id: &str,
    original_cents: i64,
    balance_cents: i64,
    status: &str,
    due_date: Option<&str>,
) {
    let customer_id = customer_id.to_string();
    let debt_id = debt_id.to_string();
    let status = status.to_string();
    let due_date = due_date.map(str::to_string);
    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES (?, ?, NULL, ?, ?, '2020-01-01', ?, ?, 'new', '2020-01-01', NULL, NULL, '2020-01-01T00:00:00Z', '2020-01-01T00:00:00Z')",
                )
                .bind(&debt_id)
                .bind(&customer_id)
                .bind(original_cents)
                .bind(balance_cents)
                .bind(&due_date)
                .bind(&status)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("seed debt");
}

#[allow(clippy::too_many_arguments)]
async fn seed_payment(
    database: &Database,
    customer_id: &str,
    debt_id: &str,
    payment_id: &str,
    amount_cents: i64,
    previous_balance_cents: i64,
    new_balance_cents: i64,
    new_status: &str,
) {
    let customer_id = customer_id.to_string();
    let debt_id = debt_id.to_string();
    let payment_id = payment_id.to_string();
    let allocation_id = format!("alloc-{payment_id}");
    let new_status = new_status.to_string();
    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
                     VALUES (?, ?, ?, '2020-01-05', ?, 'cash', NULL, NULL, NULL, 'imported', 'valid', NULL, '2020-01-05T00:00:00Z', '2020-01-05T00:00:00Z')",
                )
                .bind(&payment_id)
                .bind(format!("request-{payment_id}"))
                .bind(&customer_id)
                .bind(amount_cents)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
                     VALUES (?, ?, ?, ?, ?, ?, '2020-01-05T00:00:00Z')",
                )
                .bind(&allocation_id)
                .bind(&payment_id)
                .bind(&debt_id)
                .bind(amount_cents)
                .bind(previous_balance_cents)
                .bind(new_balance_cents)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "UPDATE debts SET current_balance_cents = ?, status = ?, updated_at = '2020-01-05T00:00:00Z' WHERE id = ?",
                )
                .bind(new_balance_cents)
                .bind(&new_status)
                .bind(&debt_id)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("seed payment");
}

#[tokio::test]
async fn create_normalizes_phone_and_audits() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer = customers::create(
        &database,
        &state,
        ContactInput {
            name: "  Acme Trading  ".to_string(),
            phone: Some("+961 (70) 123-456".to_string()),
            address: Some("   ".to_string()),
            notes: Some("  Preferred customer  ".to_string()),
        },
    )
    .await
    .expect("create customer");

    assert_eq!(customer.name, "Acme Trading");
    assert_eq!(customer.phone.as_deref(), Some("+961 (70) 123-456"));
    assert_eq!(customer.address, None);
    assert_eq!(customer.notes.as_deref(), Some("Preferred customer"));
    assert_eq!(customer.outstanding_cents, 0);
    assert_eq!(customer.active_debt_count, 0);

    let row =
        sqlx::query("SELECT phone, phone_normalized, address, notes FROM customers WHERE id = ?")
            .bind(&customer.id)
            .fetch_one(database.pool())
            .await
            .expect("read stored customer");
    let phone: Option<String> = sqlx::Row::try_get(&row, "phone").expect("phone");
    let phone_normalized: Option<String> =
        sqlx::Row::try_get(&row, "phone_normalized").expect("phone normalized");
    let address: Option<String> = sqlx::Row::try_get(&row, "address").expect("address");
    let notes: Option<String> = sqlx::Row::try_get(&row, "notes").expect("notes");
    assert_eq!(phone.as_deref(), Some("+961 (70) 123-456"));
    assert_eq!(phone_normalized.as_deref(), Some("96170123456"));
    assert_eq!(address, None);
    assert_eq!(notes.as_deref(), Some("Preferred customer"));

    assert!(
        audit_actions(&database)
            .await
            .contains(&"customer_created".to_string())
    );
}

#[tokio::test]
async fn duplicate_names_warn_but_are_allowed() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let first = customers::create(&database, &state, input("Test Customer"))
        .await
        .expect("create first customer");
    let second = customers::create(&database, &state, input(" test customer "))
        .await
        .expect("create duplicate-name customer");

    assert_ne!(first.id, second.id);

    let matches = customers::duplicates(&database, &state, "TEST CUSTOMER", None)
        .await
        .expect("find duplicates");
    assert_eq!(matches.len(), 2);

    let excluding =
        customers::duplicates(&database, &state, "test customer", Some(second.id.as_str()))
            .await
            .expect("find duplicates excluding self");
    assert_eq!(excluding.len(), 1);
    assert_eq!(excluding[0].id, first.id);
}

#[tokio::test]
async fn invalid_names_and_phones_are_rejected() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let cases = [
        ContactInput {
            name: "   ".to_string(),
            phone: None,
            address: None,
            notes: None,
        },
        ContactInput {
            name: "x".repeat(201),
            phone: None,
            address: None,
            notes: None,
        },
        ContactInput {
            name: "Phone Letters".to_string(),
            phone: Some("abc1234".to_string()),
            address: None,
            notes: None,
        },
        ContactInput {
            name: "Too Few Digits".to_string(),
            phone: Some("12345".to_string()),
            address: None,
            notes: None,
        },
        ContactInput {
            name: "Too Many Digits".to_string(),
            phone: Some("1234567890123456".to_string()),
            address: None,
            notes: None,
        },
        ContactInput {
            name: "Long Notes".to_string(),
            phone: None,
            address: None,
            notes: Some("n".repeat(2001)),
        },
    ];

    for case in cases {
        let result = customers::create(&database, &state, case).await;
        assert!(
            matches!(result, Err(AppError::Validation(_))),
            "invalid input was accepted: {result:?}"
        );
    }

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM customers")
        .fetch_one(database.pool())
        .await
        .expect("count customers");
    assert_eq!(count, 0);
}

#[tokio::test]
async fn customers_with_the_same_phone_remain_distinct() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let first = customers::create(
        &database,
        &state,
        ContactInput {
            name: "First Customer".to_string(),
            phone: Some("+961 70 123 456".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create first customer");

    let second = customers::create(
        &database,
        &state,
        ContactInput {
            name: "Second Customer".to_string(),
            phone: Some("+961 70 123 456".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create second customer with the same phone");

    assert_ne!(first.id, second.id);
    assert_eq!(first.phone, second.phone);
}

#[tokio::test]
async fn search_and_status_filters_return_expected_rows() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    customers::create(
        &database,
        &state,
        ContactInput {
            name: "Acme Trading".to_string(),
            phone: Some("+961 70 123 456".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create Acme");

    let beta = customers::create(
        &database,
        &state,
        ContactInput {
            name: "Beta Supplies".to_string(),
            phone: Some("03 123 456".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create Beta");
    customers::archive(&database, &state, &beta.id)
        .await
        .expect("archive Beta");

    let default_list = customers::list(&database, &state, None, None)
        .await
        .expect("list default");
    assert_eq!(default_list.len(), 1);
    assert_eq!(default_list[0].name, "Acme Trading");

    let archived = customers::list(&database, &state, None, Some("archived".to_string()))
        .await
        .expect("list archived");
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].name, "Beta Supplies");

    let all = customers::list(&database, &state, None, Some("all".to_string()))
        .await
        .expect("list all");
    assert_eq!(all.len(), 2);

    let by_name = customers::list(&database, &state, Some("acme".to_string()), None)
        .await
        .expect("search by name");
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].name, "Acme Trading");

    let by_phone = customers::list(&database, &state, Some("7012".to_string()), None)
        .await
        .expect("search by phone");
    assert_eq!(by_phone.len(), 1);
    assert_eq!(by_phone[0].name, "Acme Trading");

    let no_match = customers::list(&database, &state, Some("nobody".to_string()), None)
        .await
        .expect("search with no match");
    assert!(no_match.is_empty());

    let invalid = customers::list(&database, &state, None, Some("deleted".to_string())).await;
    assert!(matches!(invalid, Err(AppError::Validation(_))));
}

#[tokio::test]
async fn list_and_profile_summaries_come_from_debts_and_payments() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer = customers::create(&database, &state, input("Summary Customer"))
        .await
        .expect("create customer");
    seed_debt(
        &database,
        &customer.id,
        "debt-summary",
        500,
        500,
        "active",
        Some("2020-01-01"),
    )
    .await;
    seed_payment(
        &database,
        &customer.id,
        "debt-summary",
        "payment-summary",
        200,
        500,
        300,
        "active",
    )
    .await;

    let list = customers::list(&database, &state, Some("Summary".to_string()), None)
        .await
        .expect("list customer");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].outstanding_cents, 300);
    assert_eq!(list[0].active_debt_count, 1);
    assert_eq!(list[0].overdue_debt_count, 1);

    let profile = customers::get(&database, &state, &customer.id)
        .await
        .expect("read profile");
    assert_eq!(profile.summary.total_debt_cents, 500);
    assert_eq!(profile.summary.total_paid_cents, 200);
    assert_eq!(profile.summary.outstanding_cents, 300);
    assert_eq!(profile.summary.active_debt_count, 1);
    assert_eq!(profile.summary.paid_debt_count, 0);
    assert_eq!(profile.summary.overdue_debt_count, 1);
}

#[tokio::test]
async fn archive_requires_zero_outstanding_balance() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let blocked = customers::create(&database, &state, input("Still Owes"))
        .await
        .expect("create customer with debt");
    seed_debt(
        &database,
        &blocked.id,
        "debt-blocked",
        500,
        500,
        "active",
        None,
    )
    .await;

    let result = customers::archive(&database, &state, &blocked.id).await;
    match result {
        Err(AppError::Conflict(message)) => {
            assert!(message.contains("outstanding balance"));
        }
        other => panic!("expected archive conflict, got {other:?}"),
    }

    let status: String = sqlx::query_scalar("SELECT status FROM customers WHERE id = ?")
        .bind(&blocked.id)
        .fetch_one(database.pool())
        .await
        .expect("read blocked status");
    assert_eq!(status, "active");
    assert!(
        !audit_actions(&database)
            .await
            .contains(&"customer_archived".to_string())
    );

    let paid = customers::create(&database, &state, input("Paid Customer"))
        .await
        .expect("create paid customer");
    seed_debt(&database, &paid.id, "debt-paid", 100, 100, "active", None).await;
    seed_payment(
        &database,
        &paid.id,
        "debt-paid",
        "payment-paid",
        100,
        100,
        0,
        "paid",
    )
    .await;

    let archived = customers::archive(&database, &state, &paid.id)
        .await
        .expect("archive paid customer");
    assert_eq!(archived.status, "archived");
    assert!(archived.archived_at.is_some());

    let active = customers::list(&database, &state, None, Some("active".to_string()))
        .await
        .expect("list active");
    assert!(!active.iter().any(|value| value.id == paid.id));

    let archived_list = customers::list(&database, &state, None, Some("archived".to_string()))
        .await
        .expect("list archived");
    assert!(archived_list.iter().any(|value| value.id == paid.id));

    let restored = customers::restore(&database, &state, &paid.id)
        .await
        .expect("restore customer");
    assert_eq!(restored.status, "active");
    assert_eq!(restored.archived_at, None);

    let actions = audit_actions(&database).await;
    assert!(actions.contains(&"customer_archived".to_string()));
    assert!(actions.contains(&"customer_restored".to_string()));
}

#[tokio::test]
async fn profile_includes_guarantors_linked_through_debts() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer = customers::create(&database, &state, input("Linked Customer"))
        .await
        .expect("create customer");
    let customer_id = customer.id.clone();

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO guarantors (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
                     VALUES ('guar-1', 'Linked Guarantor', NULL, NULL, NULL, NULL, 'active', NULL, '2020-01-01T00:00:00Z', '2020-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-linked', ?, NULL, 400, 400, '2020-01-01', NULL, 'active', 'new', '2020-01-01', NULL, NULL, '2020-01-01T00:00:00Z', '2020-01-01T00:00:00Z')",
                )
                .bind(&customer_id)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO debt_guarantors (debt_id, guarantor_id, created_at) VALUES ('debt-linked', 'guar-1', '2020-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("seed guarantor link");

    let profile = customers::get(&database, &state, &customer.id)
        .await
        .expect("read profile");
    assert_eq!(profile.guarantors.len(), 1);
    assert_eq!(profile.guarantors[0].name, "Linked Guarantor");
}
