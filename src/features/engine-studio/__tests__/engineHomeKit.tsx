/**
 * Utilidades de prueba de la cabecera de Engine Studio (T1.8): «Tu motor» +
 * asistente, montados con los mismos proveedores que la app, y respuestas
 * guionizadas de los comandos que «Tu motor» consulta (estado del motor
 * gestionado y del servicio de Strata) derivadas del estado del supervisor
 * de cada prueba. No hay datos inventados fuera de lo que la prueba fija.
 */

import { StrictMode } from "react";
import { render } from "@testing-library/react";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import type { ManagedEngineStatusDto, SupervisorStatusDto } from "../../../lib/supervisor";
import type { StrataServiceStatusDto } from "../../../lib/strataService";
import { I18nProvider } from "../../../i18n/I18nProvider";
import type { PageId } from "../../../pages";
import { EngineHome } from "../EngineHome";
import type { EngineOffersState } from "../useEngineOffers";

/** Sin tarjetas de motor (como fuera de la app de escritorio): estas pruebas
 *  son del asistente; las tarjetas se prueban en `engineStudio.test.tsx`. */
const NO_OFFERS = { supported: false } as EngineOffersState;

/** Monta la cabecera con el idioma de las preferencias guardadas (T3b 4b-2:
 *  las pruebas en inglés); `renderEngineHome`, sin proveedor: español. */
export function renderEngineHomeI18n(navigate: (id: PageId) => void): void {
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <ManagedEngineStatusProvider>
              <EngineHome navigate={navigate} offers={NO_OFFERS} />
            </ManagedEngineStatusProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

export function renderEngineHome(navigate: (id: PageId) => void): void {
  render(
    <StrictMode>
      <PreferencesProvider>
        <SupervisorStatusProvider>
          <ManagedEngineStatusProvider>
            <EngineHome navigate={navigate} offers={NO_OFFERS} />
          </ManagedEngineStatusProvider>
        </SupervisorStatusProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

/** `managed_service_status` sin servicio verificado (la prueba no simula
 *  la API del motor). */
export function managedStatusFor(
  status: SupervisorStatusDto,
  engine: "basalt" | "strata",
): ManagedEngineStatusDto {
  return {
    present: status.active,
    state: status.state,
    generation: status.active ? status.generation : null,
    profileId: status.profileId,
    engine: status.active ? engine : null,
    port: null,
    url: null,
    checkedAtMs: Date.now(),
    httpStatus: null,
    identity: "notChecked",
    serviceVerified: false,
    models: [],
    errorCode: null,
    error: null,
  };
}

/** `strata_service_status` coherente con el supervisor de la prueba. */
export function strataServiceFor(
  status: SupervisorStatusDto,
  engine: "basalt" | "strata",
): StrataServiceStatusDto {
  return {
    state: status.state,
    generation: status.generation,
    engine: status.active || status.state === "error" ? engine : null,
    profileId: status.profileId,
    pid: status.pid,
    exitCode: status.exitCode,
    uptimeMs: status.uptimeMs,
    lastError: status.lastError,
    lifecycle: null,
    failure: null,
    startingDetail: null,
  };
}
