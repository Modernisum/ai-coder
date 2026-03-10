use anyhow::{Context, Result};
use fastembed::TextEmbedding;
use std::sync::{Arc, Mutex};

fn l2_normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

#[derive(Clone)]
pub struct Embedder {
    inner: Arc<Mutex<TextEmbedding>>,
}

impl Embedder {
    pub fn new_default() -> Result<Self> {
        let model = TextEmbedding::try_new(Default::default()).context("init fastembed model")?;
        Ok(Self {
            inner: Arc::new(Mutex::new(model)),
        })
    }

    pub async fn embed_passages(
        &self,
        texts: Vec<String>,
        batch_size: usize,
    ) -> Result<Vec<Vec<f32>>> {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || -> Result<Vec<Vec<f32>>> {
            let mut model = inner.lock().expect("embedder mutex poisoned");
            let prefixed: Vec<String> = texts
                .into_iter()
                .map(|t| {
                    if t.starts_with("passage:") || t.starts_with("query:") {
                        t
                    } else {
                        format!("passage: {t}")
                    }
                })
                .collect();

            let mut out = model
                .embed(prefixed, Some(batch_size))
                .context("fastembed embed")?
                .into_iter()
                .map(|e| e.to_vec())
                .collect::<Vec<Vec<f32>>>();

            for v in out.iter_mut() {
                l2_normalize(v);
            }

            Ok(out)
        })
        .await
        .context("embed task join")?
    }
}

