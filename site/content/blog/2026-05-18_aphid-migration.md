---
title: Two years and a static site generator
slug: aphid-migration
author: lhelge
created: 2026-05-18
image: /static/blog/decay.webp
description: An overdue update on the project, and why the build log has been quiet for almost two years.
tags: [blog, aphid, meta]
---

Two years ago today I published [[Aphid project|the first post]] on this
blog. The plan was to put a Nissan Leaf drivetrain in a 1961 VW Beetle and
document everything along the way.

I had a good start, and then I went quiet. Sorry about that.

# What happened?

Life happened. This was never going to be steady work towards a road-legal
car. It will likely take many years, maybe even a decade. The longer the gaps
are, the more important it is to document what we do, so that it's less
tedious to pick the project up again.

Once coding agents started getting good, I began building all kinds of
tools for myself. One was a Markdown note-taking app to replace Obsidian
at work, and that's where I learned how much you can do with a Markdown
parser. That gave me the idea to replace the Jekyll site for Aphid EV with
something that suits my writing better. I wanted a build log and a wiki side
by side, and something that survives the occasional two-year break.

I liked having a static site generator that builds the site straight from a
GitHub repo. I just wanted it to work a bit differently from Jekyll. I looked
into Hugo, which seemed flexible enough, but I couldn't find a theme I liked.

I was fairly certain that Claude and I could put together a working site
generator over a weekend or two. What I was missing was a nice-looking theme,
and when I tried Claude Design I had a way to make one.

Here we are. If procrastination has a peak, I'm fairly confident I just
found it.

# So what is aphid?

[Aphid](https://aphid.lhelge.se) is a small static site generator
I wrote for this project. The Beetle is already called *Aphid* and the
project is full of leaf jokes, so it felt rude not to keep the pun going.

There was nothing wrong with Jekyll, but aphid does a few things the way I
want them:

- The build log and the reference material are two different things. The blog
  is in date order, and next to it is a wiki with [[parts]], components and
  decisions.
- It understands `[[wiki-links]]`. If a link to [[inverter|the inverter]] or
  the [[motor|EM57 motor]] is broken, the build fails.
- It is fast, and I don't have to think about Ruby. This site builds in less
  than 10 ms.

The site you're reading is the third one published with it, and it has a new
and proper Swedish domain, <https://bladlus.se>.

# Back to the actual project?

The detour is over. The car is still not electric, the [[vcm|VCM]] still
needs firmware and the [[batteries|battery pack]] still needs cells. I'll try
to be a bit quicker with the next update, but I make no promises about how
*much* quicker.
