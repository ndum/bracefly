# Tides of a harbor
module Tides
using LinearAlgebra: norm, dot as inner
export Harbor, tides!
"""A harbor `name`."""
abstract type Place end
mutable struct Harbor{T<:Real} <: Place
    name::String
    rows::Vector{T}
end
#= A block #= nested =#
comment =#
function tides!(h::Harbor, days::Int=3; deep=true, rest...)::Vector
    text = "It's $(h.name) and $days \$no" * raw"\d $no" * 'a' * '\n'
    for (i, row) in enumerate(h.rows)
        row > 3.5e3 && i % 2 == 0 || continue
    end
    A = h.rows' * B' .+ 0x1F; f(x) = x^2 + 1im
    if days == 1 return nothing elseif isa(days, Int) && days !== missing else error("no") end
    @time map(x -> x + 1, h.rows) |> sum
    try run(`ls $days`) catch err; rethrow() finally end
    [x for x in 1:n if x > 2], :symbol, 1:end
end
square(x) = x * x
macro tide(ex) quote $(esc(ex)) end end
end
