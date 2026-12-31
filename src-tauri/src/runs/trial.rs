//! Si lo que propone el modelo está probado (T10, fase 1).
//!
//! Los modelos se olvidan de probar uno de cada seis programas, y ahí es donde más fallan. Si
//! dan la respuesta por acabada sin haberlo intentado, ForJalAI se lo recuerda una vez: uno de
//! los que probó así tenía un error, y lo arregló (gpt-oss 20B, 2026-12-25).

use std::sync::{Mutex, MutexGuard, PoisonError};

use super::command::runtime_of;
use crate::apps::ready::Runtime;

const REMINDER: &str = "(Aviso de la aplicación.) Has cambiado un programa y no lo has ejecutado \
después. Pruébalo ahora con run_command y, si falla, arréglalo. Cuando vaya bien, dilo en una \
frase, sin repetir lo que ya has explicado.";

/// Cómo van las pruebas en una respuesta.
#[derive(Default)]
pub(crate) struct Trial {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Lo último que se ha ejecutado ha ido mal.
    failing: bool,
    /// Con qué se ejecuta el último programa que ha cambiado y no ha intentado probar.
    untried: Option<Runtime>,
    /// El que está intentando probar.
    trying: Option<Runtime>,
}

impl Trial {
    fn now(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Propone un cambio en ese archivo, que se queda con ese texto.
    pub(crate) fn changed(&self, path: &str, text: &str) {
        if let Some(runtime) = runtime_of(path).filter(|_| !is_for_a_browser(text)) {
            self.now().untried = Some(runtime);
        }
    }

    /// Quiere ejecutar algo. Aunque no se pueda, o el usuario diga que no: lo ha intentado.
    pub(crate) fn tried(&self) {
        let mut now = self.now();
        if let Some(untried) = now.untried.take() {
            now.trying = Some(untried);
        }
    }

    /// Lo que ha ejecutado no ha probado nada: no había ninguna prueba. Le queda por hacer.
    pub(crate) fn nothing(&self) {
        let mut now = self.now();
        now.untried = now.trying.take();
    }

    /// Lo que ha ejecutado ha acabado, bien o mal.
    pub(crate) fn ended(&self, good: bool) {
        let mut now = self.now();
        now.failing = !good;
        now.trying = None;
    }

    pub(crate) fn is_failing(&self) -> bool {
        self.now().failing
    }

    /// Lo que hay que recordarle, si le queda algo por probar y hay con qué.
    pub(crate) fn reminder(&self, can_run: impl Fn(Runtime) -> bool) -> Option<&'static str> {
        let untried = self.now().untried.take();
        untried.is_some_and(can_run).then_some(REMINDER)
    }
}

/// Lo de una página web no se puede probar aquí: no hay navegador.
fn is_for_a_browser(text: &str) -> bool {
    ["document.", "window.", "localStorage"]
        .iter()
        .any(|mark| text.contains(mark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_recuerda_solo_lo_que_se_puede_probar_y_no_se_ha_intentado() {
        let left = |work: &dyn Fn(&Trial)| {
            let trial = Trial::default();
            work(&trial);
            trial.reminder(|runtime| runtime == Runtime::Node).is_some()
        };
        assert!(!left(&|_| {}));
        assert!(left(&|trial| trial.changed("src/a.ts", "x")));
        // Un texto, una página, o lo que no hay con qué ejecutar.
        assert!(!left(&|trial| trial.changed("leeme.md", "x")));
        assert!(!left(
            &|trial| trial.changed("app.js", "document.title = 'x'")
        ));
        assert!(!left(&|trial| trial.changed("a.py", "x")));
        // Lo intentó después, o antes.
        assert!(!left(&|trial| {
            trial.changed("a.js", "x");
            trial.tried();
            trial.changed("leeme.md", "x");
        }));
        assert!(left(&|trial| {
            trial.tried();
            trial.changed("a.js", "x");
        }));
        // Lo que ejecutó no probaba nada; y si algo ha acabado, ya está probado.
        let nothing_after = |ended: bool| {
            left(&|trial| {
                trial.changed("a.js", "x");
                trial.tried();
                if ended {
                    trial.ended(true);
                }
                trial.nothing();
            })
        };
        assert!(nothing_after(false) && !nothing_after(true));
        // Una vez.
        assert!(!left(&|trial| {
            trial.changed("a.js", "x");
            assert!(trial.reminder(|_| true).is_some());
        }));
    }
}
