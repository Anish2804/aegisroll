// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {ERC20} from "@openzeppelin/contracts/token/ERC20/ERC20.sol";

/// @title TestOnlyToken
/// @notice TEST ONLY. Freely mintable ERC-20 for local tests and the Anvil flow; refuses every
///         chain but local 31337.
contract TestOnlyToken is ERC20 {
    error LocalChainOnly(uint256 chainId);

    constructor() ERC20("AegisRoll Test Token", "TEST") {
        if (block.chainid != 31_337) revert LocalChainOnly(block.chainid);
    }

    function mint(address to, uint256 amount) external {
        _mint(to, amount);
    }
}

/// @notice TEST ONLY. Burns 1% of every transfer (fee-on-transfer behaviour).
contract TestOnlyFeeToken is ERC20 {
    constructor() ERC20("Fee Token", "FEE") {}

    function mint(address to, uint256 amount) external {
        _mint(to, amount);
    }

    function _update(address from, address to, uint256 value) internal override {
        if (from != address(0) && to != address(0)) {
            uint256 fee = value / 100;
            super._update(from, address(0), fee);
            value -= fee;
        }
        super._update(from, to, value);
    }
}

/// @notice TEST ONLY. Rejects ETH.
contract TestOnlyEthRejecter {
    receive() external payable {
        revert("no ETH");
    }
}
