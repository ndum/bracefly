# Tides of a harbor
defmodule Tides.Harbor do
  @moduledoc """
  A harbor with #{name}.
  """
  use GenServer, restart: :transient
  alias Tides.{Tide, Place, as: P}
  @limit 3.5e3
  defstruct name: "a", rows: [], open?: true
  @spec tides(%__MODULE__{}, integer) :: {:ok, list} | {:error, atom}
  def tides(%Harbor{name: name} = harbor, days \\ 3) when is_integer(days) and days > 0 do
    text = "It's #{name} and #{length(harbor.rows)} \n" <> 'chars' <> ~s(a "text") <> ~w[a b]a
    case harbor.rows do
      [] -> {:error, :empty}
      [head | _tail] when head != nil -> Enum.map(harbor.rows, &(&1.height * 2)) |> Enum.sum()
      _ -> raise ArgumentError, message: "no"
    end
  end
  defp empty?(rows), do: rows == [] or not Enum.any?(rows, fn row -> row =~ ~r/^\d+$/i end)
  if true, do: 0x1F, else: nil
end
