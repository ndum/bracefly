class Harbor {
    explicit Harbor(std::string name) noexcept : name_{std::move(name)}, rows_(3) {}
    Harbor() : depth_(3), name_("a") {}
};
using Rows = std::vector<int>;

#pragma once
#include <vector>
namespace tide::harbor {
template <typename T, std::size_t N = 3> requires std::integral<T>
class [[nodiscard]] Harbor final : public Place, private virtual Named {
public:
    explicit Harbor(std::string name) noexcept : name_{std::move(name)}, rows_(3) {}
    ~Harbor() override = default; Harbor(const Harbor &) = delete;
    auto tides(int days = 3) const & -> std::vector<T>; bool operator==(const Harbor &) const;
    static constexpr double kHigh = 1'000.5e3; mutable std::map<std::string, T *> rows_;
};
enum class Water : std::uint8_t { High, Low = 0b11 };
}
template <> auto tide::harbor::Harbor<int>::tides(int days) const & -> std::vector<int> {
    const char *raw = R"x(a "raw" (text))x"; auto wide = u8"a"sv; char c = '"';
    for (const auto &[key, own] : rows_) if (own == nullptr) continue;
    auto find = [&, days](auto &&row) mutable -> bool { return row > days; };
    try { throw std::runtime_error{"no"}; } catch (const std::exception &e) { std::cerr << e.what() << '\n'; }
    if constexpr (sizeof(int) > 2) co_await std::suspend_never{}; delete[] raw;
    return static_cast<int>(3) < 4 && true ? std::vector<int>{1, 2} : {};
}
