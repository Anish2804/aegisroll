// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Ownable, Ownable2Step} from "@openzeppelin/contracts/access/Ownable2Step.sol";
import {IERC20} from "@openzeppelin/contracts/token/ERC20/IERC20.sol";
import {SafeERC20} from "@openzeppelin/contracts/token/ERC20/utils/SafeERC20.sol";
import {ReentrancyGuardTransient} from "@openzeppelin/contracts/utils/ReentrancyGuardTransient.sol";

import {IL1Inbox} from "../interfaces/IL1Inbox.sol";
import {IRollupCore} from "../interfaces/IRollupCore.sol";
import {Withdrawals} from "../libraries/Withdrawals.sol";

/// @title L1Vault
/// @notice Custody of ETH (asset 0) and allowlisted ERC-20s: deposits into the L1 queue and
///         withdrawal claims against finalized batches (docs/specs/l1-contracts.md §3).
/// @dev The asset registry is fixed at construction and must equal the L2 genesis registry.
///      Claims cannot be paused. Owner (timelock) can only replace the guardian; the guardian
///      can only pause deposits.
contract L1Vault is Ownable2Step, ReentrancyGuardTransient {
    using SafeERC20 for IERC20;

    uint32 public constant ETH = 0;

    IL1Inbox public immutable inbox;
    IRollupCore public immutable rollup;

    /// @notice ERC-20 token of a bridged asset id (`address(0)` if not registered).
    mapping(uint32 asset => address token) public tokenOf;
    /// @notice Registered ERC-20 asset ids, in construction order (ETH excluded).
    uint32[] public assets;

    address public guardian;
    bool public depositsPaused;

    /// @notice Accounting (observability and invariant tests; not used for authorization).
    mapping(uint32 asset => uint256) public totalDeposited;
    mapping(uint32 asset => uint256) public totalClaimed;

    mapping(uint64 batch => mapping(uint256 word => uint256 bits)) private _claimed;

    event Deposited(
        uint64 indexed queueIndex,
        address indexed l1Sender,
        address indexed l2Recipient,
        uint32 asset,
        uint128 amount
    );
    event WithdrawalClaimed(
        uint64 indexed batch,
        uint64 indexed index,
        address indexed recipient,
        uint32 asset,
        uint128 amount
    );
    event GuardianSet(address guardian);
    event DepositsPausedSet(bool paused);

    error ZeroAddress();
    error InboxVaultMismatch();
    error BadAssetRegistry();
    error UnknownAsset(uint32 asset);
    error ZeroAmount();
    error AmountTooLarge();
    error DepositsArePaused();
    error OnlyGuardian();
    error BatchNotFinalized(uint64 batch);
    error AlreadyClaimed(uint64 batch, uint64 index);
    error InvalidWithdrawalProof();
    error EthTransferFailed();

    constructor(
        IL1Inbox inbox_,
        IRollupCore rollup_,
        address owner_,
        address guardian_,
        uint32[] memory assetIds,
        address[] memory tokens
    ) Ownable(owner_) {
        if (address(rollup_) == address(0) || guardian_ == address(0)) {
            revert ZeroAddress();
        }
        if (inbox_.vault() != address(this)) revert InboxVaultMismatch();
        if (assetIds.length != tokens.length) revert BadAssetRegistry();
        for (uint256 i; i < assetIds.length; ++i) {
            uint32 id = assetIds[i];
            address token = tokens[i];
            if (id == ETH || token.code.length == 0 || tokenOf[id] != address(0)) {
                // Constructor-time validation of the registry.
                // forge-lint: disable-next-line(require-revert-in-loop)
                revert BadAssetRegistry();
            }
            tokenOf[id] = token;
            assets.push(id);
        }
        inbox = inbox_;
        rollup = rollup_;
        guardian = guardian_;
        emit GuardianSet(guardian_);
    }

    // ---------------------------------------------------------------- deposits

    /// @notice Deposits `msg.value` ETH to `l2Recipient` on L2.
    function depositETH(address l2Recipient) external payable nonReentrant returns (uint64) {
        return _deposit(l2Recipient, ETH, msg.value);
    }

    /// @notice Deposits `amount` of a registered ERC-20; the amount actually received is credited.
    function depositERC20(uint32 asset, address l2Recipient, uint256 amount)
        external
        nonReentrant
        returns (uint64)
    {
        IERC20 token = IERC20(tokenOf[asset]);
        if (address(token) == address(0)) revert UnknownAsset(asset);
        uint256 before = token.balanceOf(address(this));
        token.safeTransferFrom(msg.sender, address(this), amount);
        return _deposit(l2Recipient, asset, token.balanceOf(address(this)) - before);
    }

    function _deposit(address l2Recipient, uint32 asset, uint256 amount)
        private
        returns (uint64 index)
    {
        if (depositsPaused) revert DepositsArePaused();
        if (l2Recipient == address(0)) revert ZeroAddress();
        if (amount == 0) revert ZeroAmount();
        if (amount > type(uint128).max) revert AmountTooLarge();
        totalDeposited[asset] += amount;
        // Checked above: amount <= type(uint128).max.
        // forge-lint: disable-next-line(unsafe-typecast)
        uint128 amount128 = uint128(amount);
        // The inbox is our own immutable contract and makes no external calls, so the event
        // order can't be manipulated; the index is only known after the call.
        index = inbox.enqueueDeposit(msg.sender, l2Recipient, asset, amount128);
        // forge-lint: disable-next-line(reentrancy-events)
        emit Deposited(index, msg.sender, l2Recipient, asset, amount128);
    }

    // ---------------------------------------------------------------- withdrawals

    /// @notice Whether withdrawal `(batch, index)` has been claimed.
    function isClaimed(uint64 batch, uint64 index) public view returns (bool) {
        return _claimed[batch][index >> 8] & (1 << (index & 0xff)) != 0;
    }

    /// @notice Pays out withdrawal `index` of finalized `batch` to `recipient`. Permissionless.
    /// @dev `recipient` (even zero) is whatever the L2 user signed; it is bound by the proof.
    // forge-lint: disable-next-item(missing-zero-check)
    function claimWithdrawal(
        uint64 batch,
        uint64 index,
        address recipient,
        uint32 asset,
        uint128 amount,
        bytes32[] calldata proof
    ) external nonReentrant {
        if (batch == 0 || batch > rollup.lastFinalized()) {
            revert BatchNotFinalized(batch);
        }
        if (isClaimed(batch, index)) revert AlreadyClaimed(batch, index);
        bytes32 leaf = Withdrawals.leaf(batch, index, recipient, asset, amount);
        if (!Withdrawals.verify(rollup.withdrawalsRoot(batch), leaf, index, proof)) {
            revert InvalidWithdrawalProof();
        }
        // Effects before interactions.
        _claimed[batch][index >> 8] |= 1 << (index & 0xff);
        totalClaimed[asset] += amount;
        emit WithdrawalClaimed(batch, index, recipient, asset, amount);

        if (asset == ETH) {
            // The destination is bound by a withdrawals-tree proof against a finalized batch.
            // forge-lint: disable-next-line(arbitrary-send-eth)
            (bool ok,) = recipient.call{value: amount}("");
            if (!ok) revert EthTransferFailed();
        } else {
            address token = tokenOf[asset];
            // A withdrawal of an asset unknown on L1 cannot be produced by the STF (registries
            // are equal); refuse rather than mis-pay.
            if (token == address(0)) revert UnknownAsset(asset);
            IERC20(token).safeTransfer(recipient, amount);
        }
    }

    // ---------------------------------------------------------------- governance

    /// @notice Replaces the guardian (owner = timelock).
    function setGuardian(address guardian_) external onlyOwner {
        if (guardian_ == address(0)) revert ZeroAddress();
        guardian = guardian_;
        emit GuardianSet(guardian_);
    }

    /// @notice Pauses or resumes deposits (guardian). Claims and forced txs are unaffected.
    function setDepositsPaused(bool paused) external {
        if (msg.sender != guardian) revert OnlyGuardian();
        depositsPaused = paused;
        emit DepositsPausedSet(paused);
    }

    /// @notice Number of registered ERC-20 assets.
    function assetCount() external view returns (uint256) {
        return assets.length;
    }
}
