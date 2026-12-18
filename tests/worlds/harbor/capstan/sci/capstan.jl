module Capstan
include("bar.jl")  # => import sci/bar.jl

clamp(turns) = max(turns, 0)

function wind(turns)
    clamp(turns) + rest(turns) + push(1)  # => call ::Capstan.clamp; call ::Capstan.rest; ??
end

rest(n) = n

function walk(clamp)
    clamp(2)
end
end
