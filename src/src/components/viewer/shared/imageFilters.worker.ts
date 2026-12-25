import { filterPixels, type ImageFilters } from './imageFilters.ts';

export interface FilterJob {
  id: number;
  pixels: Uint8ClampedArray;
  width: number;
  height: number;
  filters: ImageFilters;
}

const scope = self as unknown as {
  onmessage: (event: MessageEvent<FilterJob>) => void;
  postMessage: (message: unknown, transfer: Transferable[]) => void;
};

scope.onmessage = ({ data }) => {
  const pixels = filterPixels(
    data.pixels,
    data.width,
    data.height,
    data.filters
  );
  scope.postMessage({ id: data.id, pixels }, [pixels.buffer as ArrayBuffer]);
};
