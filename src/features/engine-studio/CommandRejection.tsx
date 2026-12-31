/**
 * Orden de control rechazada por el backend: su código estable, el mensaje y,
 * si los hay, los hallazgos del perfil que la motivaron. La comparten
 * «Iniciar…» de cada perfil y el Diagnóstico de Sistema.
 */

import { CircleAlert } from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import { shortageOf } from "../../lib/room";
import type { SupervisorCommandErrorDto } from "../../lib/supervisor";
import { uiText } from "../../lib/uiText";
import { MakeRoomOffer } from "../system/MakeRoom";

export function CommandRejection({ error }: { error: SupervisorCommandErrorDto }) {
  const i18n = useI18n();
  return (
    <div className="law-supervisor__error" role="alert">
      <p>
        <CircleAlert size={14} aria-hidden="true" />
        <strong>{i18n.t.supervisor.commandRejected}</strong> [{error.code}]:{" "}
        {uiText(error.message, i18n)}
      </p>
      {error.issues.length > 0 && (
        <ul className="law-supervisor__issues">
          {error.issues.map((issue) => (
            <li key={`${issue.field}:${issue.code}`}>
              <code>{issue.field}</code> [{issue.code}] {uiText(issue.message, i18n)}
            </li>
          ))}
        </ul>
      )}
      <MakeRoomOffer shortage={shortageOf(error)} />
    </div>
  );
}
