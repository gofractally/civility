import {classifyNeural} from './classifier.mjs';
self.onmessage = async ({data}) => {
  try {
    const scores = Float32Array.from(await classifyNeural(data));
    postMessage(scores,[scores.buffer]);
  } catch { postMessage(null); }
};
