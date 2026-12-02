import { expect, it } from 'vitest';
import { cn } from './utils';

it('lets local control variants override utility defaults', () => {
  expect(cn('h-8 px-3', false, 'h-9')).toBe('px-3 h-9');
});
