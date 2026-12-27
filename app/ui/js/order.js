/** The ids of a page after some of them went to another place. */
export function ordered(all, moved, { tile, isAfter }) {
  const at = typeof tile === 'string' ? tile : tile.dataset.id;
  const rest = all.filter((id) => !moved.includes(id));
  // Dropped on one of themselves: they gather there.
  let place = rest.indexOf(at);
  if (place < 0) place = all.slice(0, all.indexOf(at)).filter((id) => !moved.includes(id)).length - (isAfter ? 1 : 0);
  rest.splice(place + (isAfter ? 1 : 0), 0, ...moved);
  return rest;
}
