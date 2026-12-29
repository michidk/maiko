export async function pinReleaseLink(html, release) {
  let links = 0;
  const pinned = await new HTMLRewriter()
    .on('a.release[href="https://github.com/michidk/maiko/releases/latest"]', {
      element(element) {
        links += 1;
        element.setAttribute('href', `https://github.com/michidk/maiko/releases/tag/${release}`);
        element.append(` (${release})`);
      },
    })
    .transform(new Response(html)).text();
  if (links !== 1) throw new Error('index.html must contain one release build-tools link');
  return pinned;
}
