import { useEffect, useId, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "../../components";
import { useT } from "../../i18n/I18nProvider";
import { loadThirdParty, type ThirdParty, type ThirdPartyComponent } from "./thirdParty";

export interface ThirdPartyLicensesProps {
  /** Se puede sustituir en las pruebas. */
  load?: () => Promise<ThirdParty>;
}

/** «Licencias de terceros»: plegado no carga nada; abierto, lista y busca. */
export function ThirdPartyLicenses({ load = loadThirdParty }: ThirdPartyLicensesProps) {
  const t = useT().settings;
  const bodyId = useId();
  const [open, setOpen] = useState(false);

  return (
    <>
      <div className="law-settings__row">
        <div className="law-settings__label">
          <span className="law-settings__name">{t.licenses}</span>
          <span className="law-settings__hint">{t.licensesHint}</span>
        </div>
        <Button
          variant="secondary"
          size="sm"
          aria-expanded={open}
          aria-controls={bodyId}
          onClick={() => setOpen(!open)}
        >
          {open ? t.licensesHide : t.licensesShow}
        </Button>
      </div>
      {open && (
        <div id={bodyId} className="law-licenses">
          <LicensesBody load={load} />
        </div>
      )}
    </>
  );
}

function LicensesBody({ load }: { load: () => Promise<ThirdParty> }) {
  const t = useT().settings;
  const [data, setData] = useState<ThirdParty | "loading" | "failed">("loading");
  const [query, setQuery] = useState("");

  useEffect(() => {
    let alive = true;
    load().then(
      (loaded) => alive && setData(loaded),
      () => alive && setData("failed"),
    );
    return () => {
      alive = false;
    };
  }, [load]);

  if (data === "loading") return <p role="status">{t.licensesLoading}</p>;
  if (data === "failed") return <p role="alert">{t.licensesFailed}</p>;

  const count = (source: ThirdPartyComponent["source"]) =>
    data.components.filter((item) => item.source === source).length;
  const wanted = query.trim().toLowerCase();
  const shown = data.components.filter((item) =>
    `${item.name} ${item.version} ${item.license}`.toLowerCase().includes(wanted),
  );

  return (
    <>
      <p className="law-settings__hint">{t.licensesSummary(count("npm"), count("cargo"))}</p>
      <input
        type="search"
        className="law-licenses__search"
        value={query}
        placeholder={t.licensesSearch}
        aria-label={t.licensesSearch}
        onChange={(event) => setQuery(event.target.value)}
      />
      {shown.length === 0 ? (
        <p role="status">{t.licensesNoMatch}</p>
      ) : (
        <ul className="law-licenses__list" aria-label={t.licenses}>
          {shown.map((item) => (
            <LicenseRow key={`${item.source} ${item.name} ${item.version}`} item={item} texts={data.texts} />
          ))}
        </ul>
      )}
    </>
  );
}

function LicenseRow({ item, texts }: { item: ThirdPartyComponent; texts: string[] }) {
  const t = useT().settings;
  const detailId = useId();
  const [open, setOpen] = useState(false);
  return (
    <li>
      <button
        type="button"
        className="law-licenses__toggle"
        aria-expanded={open}
        aria-controls={detailId}
        onClick={() => setOpen(!open)}
      >
        {open ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
        <span>
          {item.name} {item.version}
        </span>
        <span className="law-licenses__id">{item.license}</span>
      </button>
      {open && (
        <div id={detailId} className="law-licenses__detail">
          {item.repository !== null && <p className="law-licenses__address">{item.repository}</p>}
          {item.texts.length === 0 && <p>{t.licensesNoText}</p>}
          {typeof item.authors === "string" && <p>{t.licensesAuthors(item.authors)}</p>}
          {/* Textos legales en su idioma original. */}
          {item.texts.map((index) => (
            <pre key={index} lang="en" className="law-licenses__text">
              {texts[index]}
            </pre>
          ))}
        </div>
      )}
    </li>
  );
}
