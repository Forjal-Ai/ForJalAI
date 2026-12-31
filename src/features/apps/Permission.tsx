/**
 * El modelo quiere usar una aplicación (T9, fase 2c), ejecutar algo del proyecto (T10, fase
 * 1) o instalar paquetes en él (fase 2): qué, con qué datos y qué puede tocar. No caduca. Los botones tardan medio
 * segundo en valer, para que un clic que ya se iba a dar no conceda nada; y el foco no se
 * mueve de donde estuviera.
 */
import { useEffect, useState, type ReactNode } from "react";
import { PackagePlus, Plug, ShieldCheck, ShieldOff, SquareTerminal } from "lucide-react";
import { Button } from "../../components";
import type { I18n } from "../../i18n";
import { joinList } from "../../i18n/format";
import { appPermit, folderName, type PermissionDto, type PermitReply } from "../../lib/apps";
import { errorText } from "../../lib/contractError";
import { getProjectStore } from "../../lib/projectStore";
import { useI18n } from "../../i18n/I18nProvider";
import { Args } from "./Args";
import { Warning } from "./AddApp";
import { appName } from "./facts";
import { Said } from "./ToolPicker";
import "./apps.css";

/** Lo que tardan los botones en valer. */
const SETTLE_MS = 500;

/** «Encerrada: solo lee «Contratos» y no tiene Internet.» */
export function reachText(permission: PermissionDto, i18n: I18n): string {
  const t = i18n.t.apps.permission;
  if (!permission.caged) return t.loose;
  const names = (access: "read" | "change") =>
    permission.folders
      .filter((folder) => folder.access === access)
      .map((folder) => t.quoted(folderName(folder.path)))
      .join(t.and);
  const [reads, changes] = [names("read"), names("change")];
  const files = [
    ...(reads === "" ? [] : [changes === "" ? t.onlyReads(reads) : t.reads(reads)]),
    ...(changes === "" ? [] : [t.changes(changes)]),
  ];
  const parts = [
    ...(files.length === 0 ? [t.seesNothing] : files),
    permission.canSend ? t.hasInternet : t.noInternet,
  ];
  return `${t.cagedReads(joinList(parts, t.and))}.`;
}

/** Lo común a cualquier permiso: qué se pide, los botones y qué puede tocar. */
function PermitCard({
  id,
  label,
  icon,
  what,
  lasting,
  onReplied,
  loose = false,
  foot,
  children,
}: {
  id: string;
  label: string;
  icon: ReactNode;
  what: ReactNode;
  /** El botón que lo permite para siempre; `null` si no se puede. */
  lasting: { label: string; hint: string } | null;
  /** Ya se ha guardado lo que se ha contestado. */
  onReplied?: (say: PermitReply) => void;
  loose?: boolean;
  foot: string;
  children: ReactNode;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps.permission;
  const [settled, setSettled] = useState(false);
  const [replied, setReplied] = useState(false);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    setSettled(false);
    setReplied(false);
    setError(null);
    const timer = setTimeout(() => setSettled(true), SETTLE_MS);
    return () => clearTimeout(timer);
  }, [id]);
  const reply = (say: PermitReply) => () => {
    setReplied(true);
    setError(null);
    appPermit(id, say).then(
      () => onReplied?.(say),
      (reason: unknown) => {
        setError(reason);
        setReplied(false);
      },
    );
  };
  const disabled = !settled || replied;
  return (
    <section
      className="law-permit"
      role="alertdialog"
      aria-label={label}
      aria-describedby={`${id}-foot`}
    >
      <div className="law-permit__head">
        <p className="law-permit__what">
          {icon}
          <span>{what}</span>
        </p>
        <div className="law-permit__buttons">
          <Button size="sm" variant="primary" disabled={disabled} onClick={reply("once")}>
            {t.once}
          </Button>
          {lasting !== null && (
            <Button
              size="sm"
              title={lasting.hint}
              disabled={disabled}
              onClick={reply("conversation")}
            >
              {lasting.label}
            </Button>
          )}
          <Button size="sm" disabled={disabled} onClick={reply("no")}>
            {t.no}
          </Button>
        </div>
      </div>
      {children}
      {error !== null && (
        <p className="law-workspace__error" role="alert">
          {t.failed(errorText(error, i18n))}
        </p>
      )}
      <p
        id={`${id}-foot`}
        className={`law-permit__foot${loose ? " law-permit__foot--loose" : ""}`}
      >
        {loose ? (
          <ShieldOff size={13} aria-hidden="true" />
        ) : (
          <ShieldCheck size={13} aria-hidden="true" />
        )}
        <span>
          {foot} {t.waits}
        </span>
      </p>
    </section>
  );
}

/** El modelo quiere ejecutar algo en la copia del proyecto (T10, fase 1). */
function RunPermission({ permission }: { permission: PermissionDto }) {
  const t = useI18n().t.coding.run.permission;
  const { command } = permission.arguments;
  return (
    <PermitCard
      id={permission.id}
      label={t.label}
      icon={<SquareTerminal size={16} aria-hidden="true" />}
      what={<strong>{t.label}</strong>}
      lasting={permission.canLast ? { label: t.lasting, hint: t.lastingHint } : null}
      onReplied={(say) => {
        if (say === "conversation") void getProjectStore().loadAbilities();
      }}
      foot={t.reach}
    >
      <pre className="law-permit__command" tabIndex={0} role="group" aria-label={t.command}>
        <Said text={typeof command === "string" ? command : JSON.stringify(command)} />
      </pre>
    </PermitCard>
  );
}

/** Un paquete que quiere instalar o quitar, y cómo está ahora. */
interface WantedPackage {
  readonly name: string;
  readonly how: "add" | "remove" | "missing" | "declared";
}

function wantedPackages(value: unknown): WantedPackage[] {
  if (!Array.isArray(value)) return [];
  return value.filter(
    (one: unknown): one is WantedPackage =>
      typeof one === "object" &&
      one !== null &&
      typeof (one as WantedPackage).name === "string" &&
      ["add", "remove", "missing", "declared"].includes((one as WantedPackage).how),
  );
}

/** El modelo quiere instalar paquetes de npm (T10, fase 2). Se pregunta siempre, y se ven
 *  los nombres: es lo que decide el usuario. */
function InstallPermission({ permission }: { permission: PermissionDto }) {
  const t = useI18n().t.coding.packages.permission;
  const { command, packages } = permission.arguments;
  const all = wantedPackages(packages);
  const of = (how: WantedPackage["how"]) => all.filter((one) => one.how === how);
  const groups = [
    { title: t.add, names: of("add") },
    { title: t.missing, names: of("missing") },
    { title: t.remove, names: of("remove") },
    // Los que ya están, solo si no hay nada más que decir.
    { title: t.declared, names: all.every(({ how }) => how === "declared") ? all : [] },
  ].filter(({ names }) => names.length > 0);
  const onlyRemoves = all.length > 0 && all.every(({ how }) => how === "remove");
  const label = onlyRemoves ? t.labelRemove : t.label;
  return (
    <PermitCard
      id={permission.id}
      label={label}
      icon={<PackagePlus size={16} aria-hidden="true" />}
      what={<strong>{label}</strong>}
      lasting={null}
      foot={t.reach}
    >
      <div className="law-permit__packages">
        {groups.map(({ title, names }) => (
          <section key={title} aria-label={title}>
            <h4>{title}</h4>
            <ul>
              {names.map(({ name }) => (
                <li key={name}>
                  <code>
                    <Said text={name} />
                  </code>
                </li>
              ))}
            </ul>
          </section>
        ))}
        <p className="law-permit__order">
          {t.command} <code>{typeof command === "string" && <Said text={command} />}</code>
        </p>
      </div>
      {!onlyRemoves && <Warning>{t.check}</Warning>}
    </PermitCard>
  );
}

function AppPermission({ permission }: { permission: PermissionDto }) {
  const i18n = useI18n();
  const t = i18n.t.apps.permission;
  const { id, tool, canLast, canSend, hasRead, caged } = permission;
  const name = appName(permission.name, i18n);
  return (
    <PermitCard
      id={id}
      label={t.label(name, tool)}
      icon={<Plug size={16} aria-hidden="true" />}
      what={
        <>
          <strong>{name}</strong> {t.wants} <code>{tool}</code>
        </>
      }
      lasting={canLast ? { label: t.lasting, hint: t.lastingHint } : null}
      loose={!caged}
      foot={reachText(permission, i18n)}
    >
      <Args args={permission.arguments} label={t.sent} none={t.noData} />
      {canSend && <Warning>{hasRead ? t.leavesRead : t.leaves}</Warning>}
    </PermitCard>
  );
}

export function Permission({ permission }: { permission: PermissionDto }) {
  if (permission.kind === "run") return <RunPermission permission={permission} />;
  if (permission.kind === "install") return <InstallPermission permission={permission} />;
  return <AppPermission permission={permission} />;
}
