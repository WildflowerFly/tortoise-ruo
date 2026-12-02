import type { ComponentProps } from 'react';
import { cn } from '@/lib/utils';

export function Button({ className, type = 'button', ...props }: ComponentProps<'button'>) {
  return <button data-slot="button" type={type} className={cn('inline-flex h-8 items-center justify-center gap-2 rounded-[10px] px-3 disabled:opacity-50', className)} {...props} />;
}
