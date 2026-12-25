import * as React from 'react';
import { useNearbyPageImage, type PageEdits } from './usePageImage.ts';

/** A page among others, one under the other. */
export default function StripPage({
  src,
  edits,
  ...rest
}: React.ComponentProps<'img'> & { src: string; edits: PageEdits }) {
  const image = React.useRef<HTMLImageElement>(null);
  const shown = useNearbyPageImage(image, src, edits);
  return <img ref={image} src={shown} {...rest} />;
}
