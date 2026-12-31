import type { ReactNode } from "react";
import { ExternalLink, Heart } from "lucide-react";
import { Card } from "../../components";
import { ForjalLogo, ForjalWordmark } from "../../brand/ForjalLogo";
import { useT } from "../../i18n/I18nProvider";
import { UpdateRow } from "../update/UpdateRow";
import { CopyButton } from "../workspace/CopyButton";
import { OpenPageButton } from "./OpenPageButton";
import { PROJECT_LINKS, type ProjectLinks } from "./projectLinks";
import { ThirdPartyLicenses } from "./ThirdPartyLicenses";

/** «Acerca de»: versión y si hay otra nueva, licencia de ForJalAI, código fuente, donaciones (si
 *  hay) y licencias de terceros. */
export function AboutCard({ links = PROJECT_LINKS }: { links?: ProjectLinks }) {
  const t = useT().settings;
  return (
    <Card title={t.about}>
      <div className="law-settings__about">
        <ForjalLogo size={64} />
        <div className="law-settings__about-text">
          <ForjalWordmark className="law-settings__wordmark" />
          <p className="law-settings__tagline">{t.tagline}</p>
          <p className="law-settings__version">{t.version(__APP_VERSION__)}</p>
          <p className="law-settings__version">{t.license(__APP_LICENSE__)}</p>
        </div>
      </div>
      <div className="law-settings__rows">
        <UpdateRow />
        <LinkRow name={t.repository} hint={links.repository ?? t.repositoryPending} address={links.repository}>
          <OpenPageButton page="repository" icon={<ExternalLink size={14} aria-hidden="true" />}>
            {t.openPage}
          </OpenPageButton>
        </LinkRow>
        {links.donations !== null && (
          <LinkRow name={t.donate} hint={t.donateHint} address={links.donations} showAddress>
            <OpenPageButton
              page="donations"
              variant="primary"
              icon={<Heart size={14} aria-hidden="true" />}
            >
              {t.donateAction}
            </OpenPageButton>
          </LinkRow>
        )}
        <ThirdPartyLicenses />
      </div>
    </Card>
  );
}

interface LinkRowProps {
  name: string;
  hint: string;
  address: string | null;
  /** La dirección va en su propia línea (si no es ya el texto de apoyo). */
  showAddress?: boolean;
  /** El botón que la abre. Sin dirección no se ve. */
  children: ReactNode;
}

function LinkRow({ name, hint, address, showAddress = false, children }: LinkRowProps) {
  const t = useT().settings;
  return (
    <div className="law-settings__row">
      <div className="law-settings__label">
        <span className="law-settings__name">{name}</span>
        <span className="law-settings__hint">{hint}</span>
        {showAddress && <span className="law-settings__hint">{address}</span>}
      </div>
      {address !== null && (
        <div className="law-settings__actions">
          {children}
          <CopyButton text={address} label={t.copyAddress} ariaLabel={t.copyAddressOf(name)} />
        </div>
      )}
    </div>
  );
}
