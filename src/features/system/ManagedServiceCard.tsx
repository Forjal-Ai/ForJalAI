import { formatClockTime } from "../../lib/format";
import { Badge, Button, Card } from "../../components";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import {
  deriveManagedEngineUiState,
  managedIdentityLabel,
  type ManagedEngineUiState,
} from "../../lib/supervisor";
import { useI18n } from "../../i18n/I18nProvider";
import { uiText } from "../../lib/uiText";

const MANAGED_UI_VARIANT: Record<ManagedEngineUiState, "neutral" | "info" | "success"> = {
  absent: "neutral",
  verifying: "info",
  verified: "success",
  unsupported: "neutral",
};

/* Motivos de descarte propios de la capa de verificación gestionada:
 * `t.engines.discard`. */

/**
 * Avisos de la vigilancia de carga (2.1E.3B.6.5.1) en la tarjeta del motor
 * gestionado. Son declaraciones de OBSERVACIÓN, no fallos: mientras el motor
 * declare `loading` el contexto vuelve a consultar solo; si el plazo se agota
 * se declara tal cual (el modelo puede seguir cargando y «Refrescar» reabre la
 * comprobación). Ningún aviso pinta el motor como averiado.
 */
/* Textos: `t.engines.watchNote` / `t.engines.watchExhausted`. */

/**
 * Conexión con el motor gestionado por la propia app (Fase 2.1E.3A). Se
 * autodetecta en el puerto real del lanzamiento activo del supervisor —nunca
 * un puerto escrito a mano— y solo muestra datos verificados por el backend
 * (posesión demostrable del puerto + identidad del motor que lanzó la
 * generación activa —Basalt o Strata, T1.7B— verificados con `/health`). El
 * puerto proviene del lanzamiento efectivo, no del perfil, que el usuario
 * puede editar durante la ejecución.
 */
export function ManagedServiceCard() {
  const {
    supported,
    result,
    error,
    checking,
    checkedAtMs,
    modelWatching,
    modelWatchExhausted,
    refresh,
  } = useManagedEngineStatus();
  const i18n = useI18n();
  const t = i18n.t.engines;

  const ui = deriveManagedEngineUiState(result, supported);
  /* Sin ejecución gestionada el DTO llega con `present === false`: se muestra
   * como ausencia, no como "verificando" (que solo aplica a una viva). */
  const badge: ManagedEngineUiState =
    ui === "unsupported"
      ? "unsupported"
      : !result?.present
        ? "absent"
        : ui === "verified"
          ? "verified"
          : "verifying";

  return (
    <Card
      title={t.managedTitle}
      description={t.managedDescription}
      actions={
        <>
          <Badge variant={MANAGED_UI_VARIANT[badge]} dot>
            {t.managedUi[badge]}
          </Badge>
          <Button
            size="sm"
            variant="secondary"
            disabled={checking}
            onClick={() => {
              void refresh();
            }}
          >
            {t.refresh}
          </Button>
        </>
      }
    >
      {error && (
        <p className="law-engine__error">
          {t.managedQueryError(error)}
        </p>
      )}
      {result === null && !error && !checking && (
        <p className="law-engine__hint">{t.notCheckedYet}</p>
      )}
      {result !== null && !result.present && (
        <p className="law-engine__hint">{t.noManagedRun}</p>
      )}
      {result !== null && result.present && (
        <>
          <dl className="law-supervisor__grid">
            <div>
              <dt>{t.supervisorStateLabel}</dt>
              <dd>{t.supervisorState[result.state]}</dd>
            </div>
            <div>
              <dt>{t.launchPort}</dt>
              <dd>{result.port ?? t.noLink}</dd>
            </div>
            <div>
              <dt>{t.launchedProfile}</dt>
              <dd>{result.profileId ?? "—"}</dd>
            </div>
            <div>
              <dt>{t.generation}</dt>
              <dd>{result.generation !== null ? `#${result.generation}` : "—"}</dd>
            </div>
            <div>
              <dt>{t.identityLabel}</dt>
              <dd>
                {/* T1.7B corrección: la etiqueta lleva el nombre del motor
                    que lanzó la ejecución (nunca «Basalt verificado» para
                    una ejecución de Strata); sin motor reconocible,
                    redacción neutra. */}
                {managedIdentityLabel(result.identity, result.engine, i18n)}
                {result.serviceVerified ? "" : t.serviceNotVerified}
              </dd>
            </div>
            <div>
              <dt>{t.reliableModels}</dt>
              <dd>{result.serviceVerified ? result.models.length : t.discardedModels}</dd>
            </div>
            {result.httpStatus !== null && (
              <div>
                <dt>HTTP</dt>
                <dd>{result.httpStatus}</dd>
              </div>
            )}
            <div>
              <dt>{t.checked}</dt>
              <dd>
                {formatClockTime(checkedAtMs ?? result.checkedAtMs, i18n.language)}
                {checking ? t.checkingSuffix : ""}
              </dd>
            </div>
          </dl>
          {result.errorCode && (
            <p className="law-engine__hint law-engine__hint--notice">
              {t.discard[result.errorCode] ?? t.discardedByBackend(
                  result.errorCode,
                  result.error === null ? null : uiText(result.error, i18n),
                )}
            </p>
          )}
          {modelWatching && (
            <p className="law-engine__hint" role="status">
              {t.watchNote}
            </p>
          )}
          {modelWatchExhausted && (
            <p className="law-engine__hint" role="status">
              {t.watchExhausted}
            </p>
          )}
        </>
      )}
    </Card>
  );
}
