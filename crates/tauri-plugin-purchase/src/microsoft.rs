//! What the Microsoft Store's answers mean, apart from the calls themselves,
//! so every platform's tests run it. `src/windows.rs` makes the calls.

use serde_json::{json, Value};

/// An add-on or a licence, as the Store names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The product id the app chose: `InAppOfferToken` in the Store's words.
    pub id: String,
    /// The Store's own id of the product, such as `9NBLGGH4TNMP`.
    pub store_id: String,
    pub price: String,
}

/// How the purchase window closed: `StorePurchaseStatus`, by its number.
///
/// `AlreadyPurchased` is `bought`. A durable add-on is then this account's. A
/// consumable is one that nobody has finished yet, and the app claims that one.
pub fn purchase_state(status: i32) -> &'static str {
    match status {
        0 | 1 => "bought",
        2 => "cancelled",
        _ => "failed",
    }
}

/// The answer to `buy`. A consumable carries no `tx`: the Store names no order
/// to the app, only to a server that asks with the keys of `keys`.
pub fn bought(state: &str, consumable: bool, store_id: &str) -> Value {
    if state == "bought" && !consumable {
        json!({ "state": state, "proof": store_id })
    } else {
        json!({ "state": state })
    }
}

/// The answer to `finish`: `StoreConsumableStatus`, by its number.
///
/// `InsufficentQuantity` means that nothing is left to finish, as after a
/// first try whose answer got lost.
pub fn finished(status: i32) -> Result<Value, String> {
    match status {
        0 | 1 => Ok(json!({})),
        2 => Err("The store could not be reached".into()),
        n => Err(format!("The store did not finish the purchase ({n})")),
    }
}

/// `{ products }`, in the order the app asked.
pub fn products(ids: &[String], items: &[Item]) -> Value {
    let found: Vec<Value> = ids
        .iter()
        .filter_map(|id| items.iter().find(|i| &i.id == id))
        .map(|i| json!({ "id": i.id, "price": i.price }))
        .collect();
    json!({ "products": found })
}

/// `{ owned }`: each asked id that one of the lists holds, once.
pub fn owned(ids: &[String], held: &[Item]) -> Value {
    let found: Vec<Value> = ids
        .iter()
        .filter_map(|id| held.iter().find(|i| &i.id == id))
        .map(|i| json!({ "id": i.id, "proof": i.store_id }))
        .collect();
    json!({ "owned": found })
}

/// The product's own id inside a SKU's, `9NBLGGH4TNMP/0010`.
pub fn product_of(sku: &str) -> &str {
    sku.split('/').next().unwrap_or(sku)
}

/// The number that makes a second `finish` of one order take nothing more.
///
/// The Store wants a GUID. An order id that is one keeps its value. Any other
/// becomes one through FNV-1a, the same at every try.
pub fn tracking(tx: &str) -> u128 {
    let hex: String = tx.chars().filter(|c| *c != '-').collect();
    if hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        if let Ok(id) = u128::from_str_radix(&hex, 16) {
            return id;
        }
    }
    tx.bytes()
        .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |h, b| {
            (h ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, store_id: &str, price: &str) -> Item {
        Item {
            id: id.into(),
            store_id: store_id.into(),
            price: price.into(),
        }
    }

    #[test]
    fn each_way_the_purchase_window_closes_has_its_state() {
        let states: Vec<_> = (0..=5).map(purchase_state).collect();
        assert_eq!(
            states,
            [
                "bought",
                "bought",
                "cancelled",
                "failed",
                "failed",
                "failed"
            ]
        );
    }

    #[test]
    fn only_a_durable_purchase_carries_a_proof() {
        assert_eq!(
            bought("bought", false, "9NPLUS"),
            json!({ "state": "bought", "proof": "9NPLUS" })
        );
        assert_eq!(
            bought("bought", true, "9NPACK"),
            json!({ "state": "bought" })
        );
        assert_eq!(
            bought("cancelled", false, "9NPLUS"),
            json!({ "state": "cancelled" })
        );
    }

    #[test]
    fn a_finish_with_nothing_left_is_done_and_a_failed_one_can_be_tried_again() {
        assert_eq!(finished(0), Ok(json!({})));
        assert_eq!(finished(1), Ok(json!({})));
        assert!(finished(2).is_err());
        assert!(finished(3).is_err());
    }

    #[test]
    fn products_and_owned_hold_only_the_ids_asked_for() {
        let items = [item("b", "9B", "$1.99"), item("a", "9A", "$0.99")];
        let ids = ["a".to_owned(), "missing".to_owned(), "b".to_owned()];
        assert_eq!(
            products(&ids, &items),
            json!({ "products": [{ "id": "a", "price": "$0.99" }, { "id": "b", "price": "$1.99" }] })
        );
        assert_eq!(
            owned(&["b".to_owned()], &items),
            json!({ "owned": [{ "id": "b", "proof": "9B" }] })
        );
        assert_eq!(owned(&ids, &[]), json!({ "owned": [] }));
    }

    #[test]
    fn a_sku_names_its_product() {
        assert_eq!(product_of("9NBLGGH4TNMP/0010"), "9NBLGGH4TNMP");
        assert_eq!(product_of("9NBLGGH4TNMP"), "9NBLGGH4TNMP");
    }

    #[test]
    fn an_order_keeps_one_tracking_id_and_two_orders_have_two() {
        assert_eq!(
            tracking("00000000-0000-0000-0000-0000000000ff"),
            0xff,
            "a GUID keeps its value"
        );
        assert_eq!(tracking("order-1"), tracking("order-1"));
        assert_ne!(tracking("order-1"), tracking("order-2"));
    }
}
