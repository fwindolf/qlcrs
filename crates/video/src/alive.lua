-- Ends the player when the program that started it is gone. Otherwise a video would cover the screen for ever.
local missed = 0
mp.register_script_message("alive", function() missed = 0 end)
mp.add_periodic_timer(1, function()
    missed = missed + 1
    if missed > 2 then mp.command("quit") end
end)
