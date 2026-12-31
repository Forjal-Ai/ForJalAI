/**
 * Memoria en disco (T12, segunda parte): avisa a Rust de qué conversación tiene delante el usuario,
 * para que guarde la que deja y recupere esta, y trae lo que se cuenta de ella en «Detalles».
 *
 * Es solo un adelanto: si no llega a tiempo, Rust la recupera al preguntar.
 */
import { useEffect, useState } from "react";
import {
  conversationMemory,
  conversationOpened,
  type ConversationMemoryDto,
} from "../../lib/diskMemory";

/** Quien pasa de una a otra buscando algo no quiere recuperarlas todas. */
export const SETTLED_MS = 600;
/** Hasta aquí no se dice nada: un texto que aparece y se va solo distrae. */
export const SLOW_MS = 400;
/** Rust la guarda tras un minuto sin preguntas: entonces cambia lo que ocupa. */
export const KEPT_MS = 70_000;

export interface DiskMemoryOptions {
  /** Solo en la app de verdad. */
  enabled: boolean;
  /** El arranque del motor que está listo; `null` = no hay ninguno. */
  engine: number | null;
  conversationId: string | null;
  /** El modelo está contestando: ahora no se toca nada. */
  answering: boolean;
  /** «Detalles» está a la vista. */
  detailed: boolean;
}

export interface DiskMemoryView {
  /** La está recuperando, y tarda. */
  recalling: boolean;
  /** Lo que se sabe de ella; `null` = nada todavía. */
  about: ConversationMemoryDto | null;
}

export function useDiskMemory(options: DiskMemoryOptions): DiskMemoryView {
  const { enabled, engine, conversationId, answering, detailed } = options;
  const [recalling, setRecalling] = useState(false);
  const [opened, setOpened] = useState(0);
  const [known, setKnown] = useState<{ id: string; about: ConversationMemoryDto } | null>(null);

  useEffect(() => {
    if (!enabled || engine === null || answering) return;
    let active = true;
    let slow: number | undefined;
    const settled = window.setTimeout(() => {
      slow = window.setTimeout(() => setRecalling(true), SLOW_MS);
      const done = (): void => {
        window.clearTimeout(slow);
        if (!active) return;
        setRecalling(false);
        setOpened((times) => times + 1);
      };
      // Si falla, el modelo la relee: no hay nada que contar.
      conversationOpened(conversationId).then(done, done);
    }, SETTLED_MS);
    return () => {
      active = false;
      window.clearTimeout(settled);
      window.clearTimeout(slow);
      setRecalling(false);
    };
  }, [enabled, engine, conversationId, answering]);

  useEffect(() => {
    if (!enabled || conversationId === null || answering || !detailed) return;
    let active = true;
    const look = (): void => {
      conversationMemory(conversationId).then(
        (about) => active && setKnown({ id: conversationId, about }),
        () => undefined,
      );
    };
    look();
    const later = window.setTimeout(look, KEPT_MS);
    return () => {
      active = false;
      window.clearTimeout(later);
    };
  }, [enabled, engine, conversationId, answering, detailed, opened]);

  return { recalling, about: known?.id === conversationId ? known.about : null };
}
