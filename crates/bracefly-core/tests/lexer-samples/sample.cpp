// A made-up file.
#include <vector>
#include "shop.hpp"

namespace shop::detail {

template <typename T, int N = 4>
class Buffer final : public Base<T> {
public:
    explicit Buffer(std::size_t size) : size_(size), data_{new T[size]} {}
    ~Buffer() override = default;
    Buffer(const Buffer &) = delete;

    [[nodiscard]] constexpr auto size() const noexcept -> std::size_t { return size_; }
    T &operator[](std::size_t index);
    virtual void draw(const Canvas &canvas) = 0;

private:
    static constexpr int kMax = 1'000'000;
    std::unique_ptr<T[]> data_;
};

} // namespace

std::vector<int> Shop::numbers(int count) const {
    std::lock_guard<std::mutex> lock(mutex_);
    std::string name("shop"), path = R"(C:\new\"folder")";
    std::vector<int> result(count, 0);
    auto raw = R"json(
      {"a": ")"}
    )json";
    for (auto &&value : result) {
        value = static_cast<int>(value * 0b1010u) + this->offset_;
    }
    std::sort(result.begin(), result.end(), [](int a, int b) { return a < b; });
    if (const auto it = map.find(name); it != map.end()) {
        std::cout << it->second.size() << u8"é" << '\\' << std::endl;
    }
    return result;
}

Shop::Shop(int size) : size_(size) {}

int main() {
    co_await run();
    throw std::runtime_error("no");
}
