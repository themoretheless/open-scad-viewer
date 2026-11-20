export const stationFrameSources = [
  'authored',
  'corrected-frenet',
  'fixed',
  'fixed-normal',
  'frenet',
  'rmf',
].flatMap(frame => ['parameter', 'arc-length'].map(clock =>
  `curved-${frame}-${clock}-station-frame-g2.r`,
))
