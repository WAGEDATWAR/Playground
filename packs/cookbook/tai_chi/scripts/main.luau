--!strict
-- Cookbook 5: an action and a system (API 0.2), working together.
--   * `tai_chi.practise` is a new action in the closed registry. Scripts never tell a pawn to do it: this
--     pack's occupation (data/game/occupations.json) names it as a duty and as leisure, and the planner
--     places it like any other.
--   * an event handler sees every finished session and makes the pawn calmer.
--   * the `settle` system (every 30-minute slot) lets the calm wear off again.
--   * the `commitment.accept_modifier` hook makes calm residents readier to meet someone they are cross with.
-- Click a tai chi teacher with developer mode on: the inspector names this pack beside the action in the
-- day's plan, beside the calm it keeps and what changes it, and beside each plan answer it moved.

local PRACTISE = "tai_chi.practise"
local MAX_CALM = 1000
local CALM_PER_SESSION = 120
local FADE_PER_SLOT = 8

eng.components.register({
  name = "poise",
  applies_to = { "pawn" },
  fields = {
    calm = eng.field.int(0, MAX_CALM, 0),
    sessions = eng.field.int(0, 1000000, 0),
  },
})

-- Walk to the place (within two tiles, so a class can share the square) and stay for the reserved time.
-- Everything here is data the engine checks at load. A pawn too tired to start fails the task with a reason
-- that names this pack; the effects apply together, when the session finishes.
pg.actions.register({
  id = "practise",
  summary = "Practise tai chi, better in company.",
  within = 2,
  restores = { { need = "social", per_hour = 60, company = true } },
  preconditions = {
    { kind = "need_at_least", need = "energy", value = 200 },
    { kind = "capacity", id = "moving", min = 500 },
  },
  effects = { { kind = "add_need", need = "energy", delta = -20 } },
})

-- Called once for each finished task, in the tick it finished. Handlers may write only their own components.
eng.events.on("task.done", function(ctx, event)
  local pawn = ctx.pawn
  if pawn == nil or event.detail.action ~= PRACTISE then
    return
  end
  local poise = pawn:get("poise")
  ctx.cmd:set_field(pawn.id, "poise", "calm", math.min(MAX_CALM, poise.calm + CALM_PER_SESSION))
  ctx.cmd:set_field(pawn.id, "poise", "sessions", math.min(1000000, poise.sessions + 1))
end)

eng.systems.register({
  id = "settle",
  cadence = "slot",
  query = { kind = "pawn", with = { "poise" } },
  writes = { "poise" },
  run = function(ctx, pawn)
    local calm = pawn:get("poise").calm
    if calm > 0 then
      ctx.cmd:set_field(pawn.id, "poise", "calm", math.max(0, calm - FADE_PER_SLOT))
    end
  end,
})

-- Asked about a pair: `ctx.pawn` was invited, `ctx.other` is asking. The answer is added to how the invitee
-- regards the other (the engine clamps the total to -300..300), and their day must still have room.
eng.hooks.on("commitment.accept_modifier", function(ctx)
  local shift = eng.math.idiv(ctx.pawn:get("poise").calm, 5)
  if shift > 0 and ctx.other:get("poise").sessions > 0 then
    shift += 50 -- they know each other from class
  end
  return shift
end)
