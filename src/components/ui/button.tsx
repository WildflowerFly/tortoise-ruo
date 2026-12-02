import type { ComponentProps } from 'react';
import { cn } from '@/lib/utils';

const variants = {
  primary: 'bg-[var(--primary)] text-[var(--on-primary)]',
  outline: 'border border-[var(--control-border)]',
  ghost: 'hover:bg-[var(--selected)]',
  danger: 'border border-[var(--negative)] text-[var(--negative)]',
};

export function Button({ className, type = 'button', variant = 'primary', ...props }: ComponentProps<'button'> & { variant?: keyof typeof variants }) {
  return <button data-slot="button" type={type} className={cn('inline-flex h-8 items-center justify-center gap-2 rounded-[10px] px-3 enabled:cursor-pointer disabled:opacity-50', variants[variant], className)} {...props} />;
}
