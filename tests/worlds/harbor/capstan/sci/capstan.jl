module Capstan
include("bar.jl")  # => import sci/bar.jl
include("knot.jl")  # => import sci/knot.jl

clamp(turns) = max(turns, 0)

function wind(turns)
    clamp(turns) + rest(turns) + push(1)  # => call ::Capstan.clamp; call ::Capstan.rest; call sci/bar.jl::push
end

rest(n) = n

function walk(clamp)
    clamp(2)
end
end
