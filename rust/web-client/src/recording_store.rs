use js_sys::{Array, Function, Promise};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, BlobPropertyBag, HtmlAnchorElement, IdbDatabase, IdbObjectStoreParameters, IdbRequest,
    IdbTransaction, IdbTransactionMode, Url, Window,
};

use super::{array, call, error, field, object, text};

const WRITE_ERROR: &str = "No se pudo guardar la grabación (cuota/almacenamiento)";

#[derive(Clone)]
pub(super) struct RecordingStore(Promise);

impl RecordingStore {
    pub(super) fn new(window: &Window) -> Self {
        Self(match Self::open(window) {
            Ok(promise) => promise,
            Err(reason) => Promise::reject(&reason),
        })
    }

    fn open(window: &Window) -> Result<Promise, JsValue> {
        let request = window
            .indexed_db()?
            .ok_or_else(|| error("No se pudo abrir el respaldo de grabaciones"))?
            .open_with_u32("copilot-screen-recordings", 1)?;
        let upgrade = request.clone();
        request.set_onupgradeneeded(Some(
            Closure::<dyn FnMut()>::new(move || {
                let create = || -> Result<(), JsValue> {
                    let db: IdbDatabase = upgrade.result()?.dyn_into()?;
                    let options = IdbObjectStoreParameters::new();
                    options.set_key_path(&"id".into());
                    db.create_object_store_with_optional_parameters("sessions", &options)?;
                    options.set_key_path(&array(&["recordId".into(), "seq".into()]));
                    db.create_object_store_with_optional_parameters("chunks", &options)?;
                    Ok(())
                };
                if create().is_err()
                    && let Some(tx) = upgrade.transaction()
                {
                    let _ = tx.abort();
                }
            })
            .into_js_value()
            .unchecked_ref(),
        ));
        Ok(Promise::new(&mut |resolve, reject| {
            let success = request.clone();
            let read_error = reject.clone();
            request.set_onsuccess(Some(
                callback(move || {
                    match success.result() {
                        Ok(db) => {
                            let _ = resolve.call1(&JsValue::UNDEFINED, &db);
                        }
                        Err(err) => {
                            let _ = read_error.call1(&JsValue::UNDEFINED, &err);
                        }
                    }
                    success.set_onsuccess(None);
                    success.set_onerror(None);
                    success.set_onupgradeneeded(None);
                })
                .unchecked_ref(),
            ));
            let failure = request.clone();
            request.set_onerror(Some(
                callback(move || {
                    failure.set_onsuccess(None);
                    failure.set_onerror(None);
                    failure.set_onupgradeneeded(None);
                    let _ = reject.call1(
                        &JsValue::UNDEFINED,
                        &error("No se pudo abrir el respaldo de grabaciones"),
                    );
                })
                .unchecked_ref(),
            ));
        }))
    }

    async fn db(&self) -> Result<IdbDatabase, JsValue> {
        JsFuture::from(self.0.clone()).await?.dyn_into()
    }

    pub(super) async fn session(&self, record: &JsValue) -> Result<(), JsValue> {
        let db = self.db().await?;
        let tx = db.transaction_with_str_and_mode("sessions", IdbTransactionMode::Readwrite)?;
        let request = tx.object_store("sessions")?.put(record)?;
        transaction(&tx, request).await?;
        Ok(())
    }

    pub(super) async fn chunk(
        &self,
        record: &JsValue,
        sequence: u32,
        blob: Blob,
    ) -> Result<(), JsValue> {
        let db = self.db().await?;
        let stores = array(&["sessions".into(), "chunks".into()]);
        let tx =
            db.transaction_with_str_sequence_and_mode(&stores, IdbTransactionMode::Readwrite)?;
        let result = (|| {
            let chunk = object(&[
                ("recordId", field(record, "id")),
                ("seq", sequence.into()),
                ("blob", blob.into()),
            ])?;
            tx.object_store("chunks")?.put(&chunk)?;
            tx.object_store("sessions")?.put(record)
        })();
        match result {
            Ok(request) => {
                transaction(&tx, request).await?;
            }
            Err(err) => {
                let _ = tx.abort();
                return Err(err);
            }
        }
        Ok(())
    }

    pub(super) async fn list(&self) -> Result<Array, JsValue> {
        let tx = self.db().await?.transaction_with_str("sessions")?;
        let request = tx.object_store("sessions")?.get_all()?;
        transaction(&tx, request).await?.dyn_into()
    }

    async fn read(&self, id: &str, sequence: u32) -> Result<JsValue, JsValue> {
        let tx = self.db().await?.transaction_with_str("chunks")?;
        let request = tx
            .object_store("chunks")?
            .get(&array(&[id.into(), sequence.into()]))?;
        let entry = transaction(&tx, request).await?;
        if entry.is_undefined() {
            return Err(error("Falta un bloque de grabación; conserva el respaldo."));
        }
        Ok(field(&entry, "blob"))
    }

    pub(super) async fn download(&self, window: &Window, record: &JsValue) -> Result<(), JsValue> {
        let chunks = field(record, "chunks").as_f64().unwrap_or_default() as u32;
        if chunks == 0 {
            return Err(error("Todavía no hay bloques guardados."));
        }
        let id = text(record, "id");
        let name = format!("reunion-{id}.webm");
        if field(window, "showSaveFilePicker").is_function() {
            let accept = object(&[("video/webm", array(&[".webm".into()]).into())])?;
            let types = object(&[
                ("description", "Grabación WebM".into()),
                ("accept", accept.into()),
            ])?;
            let options = object(&[
                ("suggestedName", name.into()),
                ("types", array(&[types.into()]).into()),
            ])?;
            let handle = promise(call(window, "showSaveFilePicker", &[options.into()])?).await?;
            let writer = promise(call(&handle, "createWritable", &[])?).await?;
            let result = async {
                for seq in 0..chunks {
                    let blob = self.read(&id, seq).await?;
                    promise(call(&writer, "write", &[blob])?).await?;
                }
                promise(call(&writer, "close", &[])?).await?;
                Ok(())
            }
            .await;
            if result.is_err()
                && let Ok(abort) = call(&writer, "abort", &[])
            {
                let _ = promise(abort).await;
            }
            return result;
        }
        if field(record, "bytes").as_f64().unwrap_or_default() > 512.0 * 1024.0 * 1024.0 {
            return Err(error(
                "Grabación mayor a512MB: usa Chrome con guardar archivo para descargar en flujo sin agotar memoria. El respaldo sigue local.",
            ));
        }
        let parts = Array::new();
        for seq in 0..chunks {
            parts.push(&self.read(&id, seq).await?);
        }
        let properties = BlobPropertyBag::new();
        properties.set_type(&text(record, "mime"));
        let blob = Blob::new_with_blob_sequence_and_options(&parts, &properties)?;
        let url = Url::create_object_url_with_blob(&blob)?;
        let document = window
            .document()
            .ok_or_else(|| error("Documento no disponible"))?;
        let link: HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
        link.set_href(&url);
        link.set_download(&name);
        link.click();
        let revoke = Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&url);
        });
        window.set_timeout_with_callback_and_timeout_and_arguments_0(
            revoke.unchecked_ref(),
            60_000,
        )?;
        Ok(())
    }
}

async fn promise(value: JsValue) -> Result<JsValue, JsValue> {
    JsFuture::from(Promise::resolve(&value)).await
}

fn callback(handler: impl FnOnce() + 'static) -> JsValue {
    Closure::once_into_js(handler)
}

async fn transaction(tx: &IdbTransaction, request: IdbRequest) -> Result<JsValue, JsValue> {
    let clear = |tx: &IdbTransaction| {
        tx.set_oncomplete(None);
        tx.set_onabort(None);
    };
    let promise = Promise::new(&mut |resolve, reject| {
        let complete = tx.clone();
        let request = request.clone();
        let on_error = reject.clone();
        tx.set_oncomplete(Some(
            callback(move || {
                clear(&complete);
                match request.result() {
                    Ok(value) => {
                        let _ = resolve.call1(&JsValue::UNDEFINED, &value);
                    }
                    Err(_) => failure(&on_error),
                }
            })
            .unchecked_ref(),
        ));
        let abort = tx.clone();
        tx.set_onabort(Some(
            callback(move || {
                clear(&abort);
                failure(&reject);
            })
            .unchecked_ref(),
        ));
    });
    JsFuture::from(promise).await
}

fn failure(reject: &Function) {
    let _ = reject.call1(&JsValue::UNDEFINED, &error(WRITE_ERROR));
}
