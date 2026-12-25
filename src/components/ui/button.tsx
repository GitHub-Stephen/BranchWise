import type { ComponentProps } from 'react'
import { cva, type VariantProps } from 'class-variance-authority'
import { clsx } from 'clsx'
import { twMerge } from 'tailwind-merge'

const buttonVariants = cva(
  'inline-flex shrink-0 items-center justify-center gap-1.5 rounded-lg px-3 h-9 text-[13px] font-medium transition-colors disabled:opacity-55',
  {
    variants: {
      variant: {
        default: 'bg-[var(--action)] text-[color:var(--on-action)] hover:opacity-90',
        outline: 'border border-[var(--rail)] bg-[var(--paper)] hover:bg-[var(--chosen)]',
        ghost: 'hover:bg-[var(--chosen)] text-[color:var(--sub)]',
      },
    },
    defaultVariants: { variant: 'default' },
  },
)

export function Button({
  className,
  variant,
  ...props
}: ComponentProps<'button'> & VariantProps<typeof buttonVariants>) {
  return (
    <button
      data-slot="button"
      type="button"
      className={twMerge(clsx(buttonVariants({ variant }), className))}
      {...props}
    />
  )
}
